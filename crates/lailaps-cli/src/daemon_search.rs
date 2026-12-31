//! Warm search for the daemon (FEL-229): the hybrid index plus its models are loaded once on a
//! dedicated thread and answer IPC v2 `search` requests from the UI.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::Instant;

use base64::Engine as _;
use lailaps_core::IndexKey;
use lailaps_ingest::{DetailedHit, HybridIndex, SearchOpts};
use lailaps_ipc::{FolderDto, HitModality, HitReasonDto, IpcResponse, QueryPriorDto, ReasonKind, SearchHitDto};
use lailaps_search::priors::{FileType, QueryModality, Season, TimeHint};
use lailaps_search::{ascii_fold_lowercase, is_stopword, SearchResultHit};
use tokio::sync::oneshot;

/// Upper bound on `limit` from the socket; the UI asks for 14 hits and 20–50 folders.
const MAX_LIMIT: usize = 100;
/// Edge of the square JPEG thumbnails (photo strip + preview column).
const THUMB_SIZE: u32 = 384;
/// Thumbnails travel inline as `data:` URLs (~40 KB each); this cap keeps an answer far below the
/// 4 MiB IPC frame even at `MAX_LIMIT` photo hits. The UI shows 14.
const MAX_THUMBS: usize = 24;

pub struct SearchJob {
    pub query: String,
    pub limit: usize,
    pub request_id: u64,
    pub scope: Vec<String>,
    pub disabled_priors: Vec<String>,
    pub reply: oneshot::Sender<IpcResponse>,
}

/// Work for the thread that owns the index.
pub enum Job {
    Search(SearchJob),
    /// IPC `list_folders` for the `/` picker.
    Folders { prefix: String, limit: usize, reply: oneshot::Sender<IpcResponse> },
    /// The index on disk is newer than the loaded one.
    Reload,
    /// Indexed folders that cannot be reached right now (unplugged or network drive).
    Offline(Vec<PathBuf>),
    /// Frees the index and its models and ends the thread; waiting jobs get no answer.
    Stop,
}

/// Starts the search thread. The index owns llama.cpp/ONNX sessions, so it stays on this one
/// thread; jobs queue up, and a job overtaken by a newer `request_id` in the queue is skipped
/// (the user has typed on). A running search is not interrupted.
///
/// Send [`Job::Stop`] and join the thread before the process ends: ggml aborts in `exit()` while a
/// Metal model is still loaded.
pub fn spawn_search_worker(index_dir: PathBuf, workspace_root: PathBuf, key: IndexKey) -> (mpsc::Sender<Job>, JoinHandle<()>) {
    let (tx, rx) = mpsc::channel::<Job>();
    let key = Arc::new(key);
    let thumbs = Thumbs::spawn(index_dir.join("thumbs"), Arc::clone(&key));
    let worker = std::thread::spawn(move || {
        let t = Instant::now();
        let mut loaded = HybridIndex::open(&index_dir, &workspace_root, &key);
        match &loaded {
            Ok(_) => tracing::info!("search index warm in {} ms", t.elapsed().as_millis()),
            Err(e) => tracing::warn!("search unavailable: {e:#}"),
        }
        let mut offline: Vec<PathBuf> = Vec::new();
        while let Ok(first) = rx.recv() {
            let mut batch = vec![first];
            batch.extend(rx.try_iter());
            if batch.iter().any(|j| matches!(j, Job::Stop)) {
                return;
            }
            let newest = batch
                .iter()
                .filter_map(|j| match j {
                    Job::Search(s) => Some(s.request_id),
                    Job::Folders { .. } | Job::Reload | Job::Offline(_) | Job::Stop => None,
                })
                .max()
                .unwrap_or(0);
            for job in batch {
                let job = match job {
                    Job::Search(s) => s,
                    Job::Stop => return,
                    Job::Offline(folders) => {
                        offline = folders;
                        continue;
                    }
                    Job::Reload => {
                        let t = Instant::now();
                        match &mut loaded {
                            Ok(idx) => match idx.reload(&index_dir, &key) {
                                Ok(()) => tracing::info!("index reloaded in {} ms", t.elapsed().as_millis()),
                                Err(e) => tracing::warn!("keeping the loaded index: {e:#}"),
                            },
                            // No index at start: the first build has just finished.
                            Err(_) => loaded = HybridIndex::open(&index_dir, &workspace_root, &key),
                        }
                        continue;
                    }
                    Job::Folders { prefix, limit, reply } => {
                        let resp = match &loaded {
                            Ok(idx) => IpcResponse::Folders {
                                folders: idx
                                    .list_folders(&prefix, limit.clamp(1, MAX_LIMIT))
                                    .into_iter()
                                    .map(|(path, file_count)| FolderDto { path, file_count })
                                    .collect(),
                            },
                            Err(e) => error(&format!("Kein Suchindex verfügbar: {e:#}")),
                        };
                        let _ = reply.send(resp);
                        continue;
                    }
                };
                let resp = if is_superseded(job.request_id, newest) {
                    error("superseded by a newer search")
                } else {
                    match &loaded {
                        Ok(idx) => answer(idx, &job, Some(&thumbs), &offline),
                        Err(e) => error(&format!("Kein Suchindex verfügbar: {e:#}")),
                    }
                };
                let _ = job.reply.send(resp);
            }
        }
    });
    (tx, worker)
}

/// `0` is "no id" (e.g. a scripted client) and is never skipped.
fn is_superseded(request_id: u64, newest: u64) -> bool {
    request_id != 0 && request_id < newest
}

fn error(message: &str) -> IpcResponse {
    IpcResponse::Error { message: message.into() }
}

/// Thumbnail cache next to the index (same `0700` folder and backup exclusion), keyed by content
/// hash so renames keep their thumbnail and no path leaks into a file name. Each thumbnail is
/// sealed with the index key (FEL-226) and reaches the UI as a `data:` URL, never as a plaintext
/// file. A separate thread fills the cache after the answer is sent, so a search never waits for
/// image decoding: a photo gets its thumbnail from the next answer on (the window asks again).
struct Thumbs {
    dir: PathBuf,
    key: Arc<IndexKey>,
    todo: mpsc::Sender<(PathBuf, PathBuf)>,
}

impl Thumbs {
    fn spawn(dir: PathBuf, key: Arc<IndexKey>) -> Self {
        let (todo, rx) = mpsc::channel::<(PathBuf, PathBuf)>();
        let worker_dir = dir.clone();
        let worker_key = Arc::clone(&key);
        std::thread::spawn(move || {
            if let Err(e) = std::fs::create_dir_all(&worker_dir) {
                return tracing::warn!("thumbnails off: {e:#}");
            }
            // Plaintext JPEGs from before FEL-226.
            for e in std::fs::read_dir(&worker_dir).into_iter().flatten().flatten() {
                if e.path().extension().is_some_and(|x| x == "jpg" || x == "tmp") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            let prov = lailaps_os::default_provenance_reader();
            let mut failed = HashSet::new();
            for (src, dst) in rx {
                if dst.is_file() || failed.contains(&src) {
                    continue;
                }
                // Reading an evicted iCloud/OneDrive original would download it (PLAN §6).
                let local = prov.inspect(&src).is_ok_and(|p| !p.cloud_state.is_cloud_stub());
                let ok = local
                    && lailaps_search::thumbnail_jpeg(&src, THUMB_SIZE).and_then(|j| worker_key.write_file(&dst, &j)).is_ok();
                if !ok {
                    failed.insert(src);
                }
            }
        });
        Self { dir, key, todo }
    }

    /// The cached thumbnail as a `data:` URL, or `None` after queueing it (photos only).
    fn get(&self, hash: &str, src: &Path, reachable: bool) -> Option<String> {
        let dst = self.dir.join(format!("{hash}.thumb"));
        match self.key.read_file(&dst) {
            Ok(jpeg) => Some(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(&*jpeg))),
            Err(_) => {
                // A failed source is not tried again, so do not queue one that is only unplugged.
                if reachable {
                    let _ = self.todo.send((src.to_path_buf(), dst));
                }
                None
            }
        }
    }
}

fn answer(
    idx: &HybridIndex,
    job: &SearchJob,
    thumbs: Option<&Thumbs>,
    offline: &[PathBuf],
) -> IpcResponse {
    let to_dto = |(i, d): (usize, DetailedHit)| hit_dto(d, &job.query, thumbs.filter(|_| i < MAX_THUMBS), offline);
    let off = |prefix: &str| job.disabled_priors.iter().any(|k| k.starts_with(prefix));
    let opts = SearchOpts { modality_prior: !off("kind:"), time_prior: !off("time") };
    let limit = job.limit.clamp(1, MAX_LIMIT);
    let scope: Vec<PathBuf> = job.scope.iter().map(PathBuf::from).collect();
    let t = Instant::now();
    if job.query.trim().is_empty() {
        // A chosen folder without a query lists its newest files (PLAN §3.4).
        let newest = if scope.is_empty() { Vec::new() } else { idx.newest(limit, &scope) };
        return IpcResponse::SearchResults {
            request_id: job.request_id,
            hits: newest.into_iter().enumerate().map(to_dto).collect(),
            latency_ms: (t.elapsed().as_secs_f64() * 10_000.0).round() / 10.0,
            priors: Vec::new(),
        };
    }
    let hits = match idx.search_detailed(&job.query, limit, opts, &scope) {
        Ok(h) => h.into_iter().enumerate().map(to_dto).collect(),
        Err(e) => return error(&format!("Suche fehlgeschlagen: {e:#}")),
    };
    let (modality, file_type, time) = idx.query_priors(&job.query);
    IpcResponse::SearchResults {
        request_id: job.request_id,
        hits,
        latency_ms: (t.elapsed().as_secs_f64() * 10_000.0).round() / 10.0,
        priors: prior_chips(modality, file_type, time),
    }
}

fn hit_dto(d: DetailedHit, query: &str, thumbs: Option<&Thumbs>, offline: &[PathBuf]) -> SearchHitDto {
    let mut reasons = Vec::new();
    let mut add = |kind, label: String| reasons.push(HitReasonDto { kind, label });
    if d.keyword {
        add(ReasonKind::Text, contains_label(query, &d));
    }
    if d.semantic {
        add(ReasonKind::Text, "ähnliche Bedeutung".into());
    }
    if d.photo {
        add(ReasonKind::ImageContent, "passendes Motiv".into());
    }
    if let Some(p) = &d.place {
        add(ReasonKind::Place, format!("Ort {}", capitalize(p)));
    }
    if d.time_match {
        if let Some(date) = &d.date {
            add(ReasonKind::Date, format!("Datum {}", month_year(date)));
        }
    }
    let modality = modality_of(&d.hit.filename);
    // shortcut: photos only; PDF page previews need a renderer, add one if the preview column misses it.
    let is_offline = offline.iter().any(|f| d.hit.abs_path.starts_with(f));
    let thumbnail_path = match (modality, thumbs) {
        (HitModality::Photo, Some(t)) => t.get(&d.hit.content_blake3, &d.hit.abs_path, !is_offline),
        _ => None,
    };
    SearchHitDto {
        modality,
        abs_path: d.hit.abs_path.to_string_lossy().into_owned(),
        filename: display_name(&d.hit),
        score: d.hit.score,
        badge: if is_offline { format!("Laufwerk nicht verbunden · {}", d.hit.badge) } else { d.hit.badge },
        snippet: d.snippet,
        date: d.date,
        reasons,
        thumbnail_path,
    }
}

/// "enthält „Kaution“": the query words that name or snippet really show. Others may match elsewhere in
/// the file, which only the index knows.
fn contains_label(query: &str, d: &DetailedHit) -> String {
    let words = |s: &str| -> Vec<String> { s.split(|c: char| !c.is_alphanumeric()).map(str::to_string).collect() };
    let shown = ascii_fold_lowercase(&format!("{} {}", d.hit.filename, d.snippet.as_deref().unwrap_or_default()));
    let shown = words(&shown);
    let mut found: Vec<String> = Vec::new();
    for w in words(query) {
        let folded = ascii_fold_lowercase(&w);
        let hit = folded.len() >= 3 && !is_stopword(&folded) && shown.iter().any(|s| s.starts_with(&folded));
        if hit && !found.contains(&w) {
            found.push(w);
        }
    }
    if found.is_empty() {
        return "passende Wörter".into();
    }
    format!("enthält „{}“", found.join("“, „"))
}

/// Chips for what the parser understood; keys are what the UI sends back in `disabled_priors`.
fn prior_chips(modality: QueryModality, file_type: Option<FileType>, time: TimeHint) -> Vec<QueryPriorDto> {
    let mut out = Vec::new();
    let mut kind = |key: &str, label: &str| out.push(QueryPriorDto { key: format!("kind:{key}"), label: format!("Typ: {label}") });
    match (modality, file_type) {
        (_, Some(FileType::Spreadsheet)) => kind("spreadsheet", "Tabelle"),
        (_, Some(FileType::TextDocument)) => kind("word", "Word-Dokument"),
        (_, Some(FileType::Slides)) => kind("slides", "Präsentation"),
        (_, Some(FileType::Pdf)) => kind("pdf", "PDF"),
        (QueryModality::Photo, None) => kind("photo", "Foto"),
        (QueryModality::Document, None) => kind("document", "Dokument"),
        (QueryModality::Unknown, None) => {}
    }
    if !time.is_empty() {
        let season = time.season.map(|s| match s {
            Season::Spring => "Frühling",
            Season::Summer => "Sommer",
            Season::Autumn => "Herbst",
            Season::Winter => "Winter",
        });
        let label = [season.map(str::to_string), time.year.map(|y| y.to_string())].into_iter().flatten().collect::<Vec<_>>().join(" ");
        out.push(QueryPriorDto { key: "time".into(), label: format!("Zeit: {label}") });
    }
    out
}

fn modality_of(filename: &str) -> HitModality {
    let ext = filename.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" | "heic" | "heif" | "png" | "gif" | "webp" | "tif" | "tiff" | "dng" | "raw" | "cr2" | "nef" | "arw" => HitModality::Photo,
        "pdf" => HitModality::Pdf,
        "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "pages" => HitModality::Document,
        "xls" | "xlsx" | "ods" | "csv" | "numbers" => HitModality::Spreadsheet,
        "ppt" | "pptx" | "odp" | "key" => HitModality::Slides,
        _ => HitModality::Other,
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "März", "Apr", "Mai", "Juni", "Juli", "Aug", "Sep", "Okt", "Nov", "Dez"];

/// Files inside an Apple Photos library are named by UUID, which tells nobody anything: show place
/// and capture date from the badge instead ("Bariloche · 14. Jan 2019"). Other files keep their name.
pub fn display_name(hit: &SearchResultHit) -> String {
    let in_library = hit.abs_path.ancestors().any(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("photoslibrary")));
    if !in_library {
        return hit.filename.clone();
    }
    let mut parts = hit.badge.split(" · ");
    let kind = match parts.next() {
        Some("Foto") => "Foto",
        Some(k) if k.starts_with("Dok-Foto") => "Foto mit Text",
        Some("MOV" | "MP4" | "M4V") => return "Video".into(),
        _ => return hit.filename.clone(),
    };
    let about: Vec<String> = parts
        .map(|p| match (p.get(0..4), p.get(5..7).and_then(|m| m.parse::<usize>().ok()), p.get(8..10)) {
            (Some(y), Some(m @ 1..=12), Some(d)) if p.len() == 10 => {
                format!("{}. {} {y}", d.trim_start_matches('0'), MONTHS[m - 1])
            }
            _ => p.split(',').next().unwrap_or(p).to_string(), // town without region and country
        })
        .collect();
    match (about.is_empty(), kind) {
        (true, _) => kind.into(),
        (false, "Foto") => about.join(" · "),
        (false, _) => format!("{kind} · {}", about.join(" · ")),
    }
}

fn month_year(date: &str) -> String {
    match (date.get(0..4), date.get(5..7).and_then(|m| m.parse::<usize>().ok())) {
        (Some(y), Some(m @ 1..=12)) => format!("{} {y}", MONTHS[m - 1]),
        _ => date.to_string(),
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lailaps_ingest::HybridMode;

    #[test]
    fn hit_and_prior_mapping() {
        let d = DetailedHit {
            hit: SearchResultHit {
                abs_path: "/x/Fotos/IMG_1.HEIC".into(),
                content_blake3: "h".into(),
                filename: "IMG_1.HEIC".into(),
                score: 1.0,
                badge: "Foto".into(),
            },
            date: Some("2019-01-14".into()),
            keyword: false,
            semantic: false,
            photo: true,
            time_match: true,
            place: Some("bariloche".into()),
            snippet: None,
        };
        let dto = hit_dto(d.clone(), "", None, &[]);
        assert_eq!(hit_dto(d.clone(), "", None, &["/x".into()]).badge, "Laufwerk nicht verbunden · Foto");
        assert_eq!(dto.modality, HitModality::Photo);
        let labels: Vec<_> = dto.reasons.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["passendes Motiv", "Ort Bariloche", "Datum Jan 2019"]);

        let label = |query: &str| contains_label(query, &DetailedHit { snippet: Some("§ 4 Kaution für die Wohnung".into()), ..d.clone() });
        assert_eq!(label("die kaution der Wohnungen Lissabon"), "enthält „kaution“");
        assert_eq!(label("Kaution IMG_1"), "enthält „Kaution“, „IMG“");
        assert_eq!(label("Lissabon"), "passende Wörter");

        let chips = prior_chips(QueryModality::Photo, None, TimeHint { year: Some(2026), season: Some(Season::Summer) });
        let chips: Vec<_> = chips.iter().map(|c| (c.key.as_str(), c.label.as_str())).collect();
        assert_eq!(chips, [("kind:photo", "Typ: Foto"), ("time", "Zeit: Sommer 2026")]);
        assert!(prior_chips(QueryModality::Unknown, None, TimeHint::default()).is_empty());
        let excel = prior_chips(QueryModality::Document, Some(FileType::Spreadsheet), TimeHint::default());
        assert_eq!(excel.len(), 1, "one type chip switches both type hints off");
    }

    #[test]
    fn photo_library_hits_get_a_readable_name() {
        let name = |path: &str, badge: &str| {
            display_name(&SearchResultHit {
                abs_path: path.into(),
                content_blake3: "h".into(),
                filename: "C366-B8.heic".into(),
                score: 1.0,
                badge: badge.into(),
            })
        };
        let lib = "/x/Photos Library.photoslibrary/originals/C/C366-B8.heic";
        assert_eq!(name(lib, "Foto · Bariloche, Río Negro, Argentina · 2019-01-14"), "Bariloche · 14. Jan 2019");
        assert_eq!(name(lib, "Foto · 2022-01-03"), "3. Jan 2022");
        assert_eq!(name(lib, "Foto"), "Foto");
        assert_eq!(name(lib, "Dok-Foto · 2022-03-14"), "Foto mit Text · 14. März 2022");
        assert_eq!(name(lib, "Dok-Foto (OCR)"), "Foto mit Text");
        assert_eq!(name(lib, "MOV · nur Name"), "Video");
        assert_eq!(name("/x/Fotos/C366-B8.heic", "Foto · 2022-01-03"), "C366-B8.heic", "only inside a library");
    }

    #[test]
    fn only_overtaken_ids_are_skipped() {
        assert!(is_superseded(3, 4));
        assert!(!is_superseded(4, 4), "the newest query runs");
        assert!(!is_superseded(0, 9), "id 0 means no id");
    }

    #[test]
    fn thumbnail_cache_is_encrypted_and_served_inline() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("foto.png");
        image::RgbImage::from_pixel(50, 30, image::Rgb([0, 120, 0])).save(&src).unwrap();
        let cache = dir.path().join("thumbs");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("legacy.jpg"), b"plaintext").unwrap();
        let thumbs = Thumbs::spawn(cache.clone(), Arc::new(IndexKey::ephemeral().unwrap()));

        assert_eq!(thumbs.get("h1", &src, true), None, "first answer only queues it");
        let sealed = cache.join("h1.thumb");
        for _ in 0..200 {
            if sealed.is_file() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let url = thumbs.get("h1", &src, true).expect("thumbnail after the worker ran");
        let jpeg = base64::engine::general_purpose::STANDARD.decode(url.strip_prefix("data:image/jpeg;base64,").unwrap()).unwrap();
        assert_eq!(image::load_from_memory(&jpeg).unwrap().width(), THUMB_SIZE);
        let on_disk = std::fs::read(&sealed).unwrap();
        assert!(image::load_from_memory(&on_disk).is_err() && !on_disk.starts_with(&[0xFF, 0xD8]), "plaintext JPEG on disk");
        assert!(!cache.join("legacy.jpg").exists());
        assert_eq!(thumbs.get("h2", &dir.path().join("gone.jpg"), true), None, "undecodable stays without thumbnail");
    }

    /// ggml aborts in `exit()` while a Metal model is still loaded, so this needs a real process end:
    /// the test runs itself again as a child (skipped if `setup` has not run).
    #[test]
    fn process_ends_cleanly_with_loaded_models() {
        const CHILD: &str = "LAILAPS_TEST_EXIT_CHILD";
        let ws = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        if !ws.join("models/qwen3-embedding/Qwen3-Embedding-0.6B-Q8_0.gguf").is_file()
            || !ws.join("models/siglip2/text_model_int8.onnx").is_file()
        {
            eprintln!("skipping: models not downloaded");
            return;
        }
        if std::env::var_os(CHILD).is_none() {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "daemon_search::tests::process_ends_cleanly_with_loaded_models", "--nocapture"])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(out.status.success(), "{}: {}", out.status, String::from_utf8_lossy(&out.stderr));
            return;
        }
        let corpus = tempfile::tempdir().unwrap();
        std::fs::write(corpus.path().join("miete.txt"), "Mietvertrag Wohnung Lissabon").unwrap();
        let store = tempfile::tempdir().unwrap();
        let key = IndexKey::ephemeral().unwrap();
        let roots = [corpus.path().to_path_buf()];
        HybridIndex::build_for_roots(&roots, &ws, HybridMode::PriorsEvent, Some((store.path(), &key))).unwrap();

        let (jobs, worker) = spawn_search_worker(store.path().into(), ws, key);
        // The folder watcher holds a sender until the process is gone.
        std::mem::forget(jobs.clone());
        let search = || {
            let (reply, answer) = oneshot::channel();
            let (query, scope) = ("Mietvertrag".into(), Vec::new());
            jobs.send(Job::Search(SearchJob { query, limit: 5, request_id: 0, scope, disabled_priors: Vec::new(), reply })).ok().unwrap();
            answer
        };
        let resp = search().blocking_recv().unwrap();
        assert!(matches!(&resp, IpcResponse::SearchResults { hits, .. } if hits.len() == 1), "{resp:?}");

        let _running = search();
        let t = Instant::now();
        jobs.send(Job::Stop).ok().unwrap();
        worker.join().unwrap();
        assert!(t.elapsed().as_secs() < 5, "the app kills a daemon that takes longer");
    }
}
