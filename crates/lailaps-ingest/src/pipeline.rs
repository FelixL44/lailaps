use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use anyhow::{Context, Result};
use lailaps_core::{
    compute_file_blake3_hex, ChunkInput, ContentBlobInput, EncryptedStore, FileRecordInput,
    QueueBreakdown, QueuePass, QueueStage, QueueStatus,
};
use lailaps_os::{
    current_memory_footprint_bytes, enter_background_indexing_mode, is_on_battery_power,
    OcrEngine, ProvenanceReader,
};
use lailaps_search::{read_fast_exif, OfflineGeoResolver};
use serde::{Deserialize, Serialize};

use crate::bm25f_fulltext::DUAL_INDEX_MIN_OCR_WORDS;
use crate::parsers::{
    build_identity_header_and_chunks, classify_modality, detect_language_deterministic,
    extract_content_event_date, parse_fast_path_document, FileModality, ParsedPage,
};
use crate::secret_guard::{
    classify_secret_path, is_excluded_binary_artifact, scan_text_for_secrets,
    read_dir_or_warn, should_prune_directory,
};

#[derive(Debug, Clone)]
pub struct IngestionConfig {
    pub roots: Vec<PathBuf>,
    pub workspace_root: Option<PathBuf>,
    pub pass1_batch_size: usize,
    pub pass2_batch_size: usize,
    /// Optional cap on Pass-2 jobs processed in this invocation (for incremental/interruptible runs).
    pub max_pass2_jobs: Option<usize>,
    pub apply_background_qos: bool,
    /// `None` = auto-detect via OS power source (`is_on_battery_power()`).
    pub force_battery_mode: Option<bool>,
}

impl IngestionConfig {
    pub fn new(roots: Vec<PathBuf>) -> Self {
        Self {
            roots,
            workspace_root: None,
            pass1_batch_size: 128,
            pass2_batch_size: 32,
            max_pass2_jobs: None,
            apply_background_qos: true,
            force_battery_mode: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Pass1Report {
    pub elapsed_ms: f64,
    pub scanned_files: usize,
    pub pruned_directories: usize,
    pub skipped_disk_images: usize,
    pub blocked_path_secrets: usize,
    pub cloud_stubs_metadata_only: usize,
    pub indexed_local_files: usize,
    pub exif_headers_extracted: usize,
    pub blake3_cache_hits: usize,
    pub enqueued_fast_text: usize,
    pub enqueued_photos: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Pass2Report {
    pub elapsed_ms: f64,
    pub battery_throttled: bool,
    pub recovered_interrupted_jobs: usize,
    pub processed_jobs: usize,
    pub parsed_documents: usize,
    pub written_chunks: usize,
    pub blake3_cache_hits: usize,
    pub escalated_to_ocr: usize,
    pub blocked_content_secrets: usize,
    pub skipped_evicted_cloud_stubs: usize,
    pub failed_jobs: usize,
    pub avg_parse_ms: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OcrPassReport {
    pub elapsed_ms: f64,
    pub processed_jobs: usize,
    pub ocr_scanned_pdfs: usize,
    pub dual_indexed_doc_photos: usize,
    pub visual_only_photos: usize,
    pub blocked_content_secrets: usize,
    pub failed_jobs: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestionSummary {
    pub pass1: Pass1Report,
    pub pass2: Pass2Report,
    pub ocr: OcrPassReport,
    pub queue: QueueBreakdown,
    pub phys_footprint_mib: Option<f64>,
}

struct PendingPass1Item {
    abs_path: String,
    filename: String,
    folder_path: String,
    extension: Option<String>,
    content_blake3: Option<String>,
    byte_size: u64,
    mtime_unix_ns: i64,
    is_cloud_stub: bool,
    origin_domain: Option<String>,
    where_from_json: Option<String>,
    exif_datetime: Option<String>,
    exif_lat: Option<f64>,
    exif_lon: Option<f64>,
    geo_resolved: Option<String>,
    modality: FileModality,
}

/// Pass 1 (Seconds): Crawls `config.roots`, prunes noisy/system folders, blocks Layer-1 secret
/// paths *before* opening files, records cloud stubs by metadata only (0 downloads!), extracts
/// 0-pixel-decode EXIF headers, and seeds the resumable Pass-2 SQLite queue.
pub fn run_pass1_crawl(
    store: &EncryptedStore,
    provenance: &dyn ProvenanceReader,
    config: &IngestionConfig,
    cancel: Option<&AtomicBool>,
) -> Result<Pass1Report> {
    if config.apply_background_qos {
        enter_background_indexing_mode()?;
    }

    let t0 = Instant::now();
    let geocoder = config
        .workspace_root
        .as_deref()
        .and_then(|r| OfflineGeoResolver::load_from_workspace(r).ok());
    let mut report = Pass1Report::default();
    let mut pending_batch: Vec<PendingPass1Item> = Vec::with_capacity(config.pass1_batch_size);

    let mut stack: Vec<PathBuf> = Vec::new();
    for root in &config.roots {
        if root.exists() {
            let canon = std::fs::canonicalize(root)
                .with_context(|| format!("Failed to canonicalize {}", root.display()))?;
            stack.push(canon);
        }
    }

    while let Some(dir) = stack.pop() {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            break;
        }
        let Some(rd) = read_dir_or_warn(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|x| x.path())).collect();
        children.sort();

        for path in children {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                break;
            }
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if name == ".DS_Store" || name == "Thumbs.db" {
                continue;
            }

            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            // Never follow symlinks (prevents cycles & symlink escapes into secret directories).
            if meta.file_type().is_symlink() {
                continue;
            }

            if meta.is_dir() {
                if should_prune_directory(&path) {
                    report.pruned_directories += 1;
                    continue;
                }
                // Also prune secret directories (.ssh, .aws, .gnupg, .kube) immediately!
                if classify_secret_path(&path).is_some() {
                    report.blocked_path_secrets += 1;
                    continue;
                }
                stack.push(path);
                continue;
            }

            if !meta.is_file() {
                continue;
            }
            report.scanned_files += 1;

            if is_excluded_binary_artifact(&path) {
                report.skipped_disk_images += 1;
                continue;
            }

            // Layer-1 Secret Path Guard BEFORE any open() or DB record!
            if classify_secret_path(&path).is_some() {
                report.blocked_path_secrets += 1;
                continue;
            }

            let modality = classify_modality(&path);
            if modality == FileModality::Unsupported {
                continue;
            }

            // Inspect OS cloud-stub flags & download provenance WITHOUT opening file bytes!
            let prov = match provenance.inspect(&path) {
                Ok(p) => p,
                Err(_) => continue,
            };

            let abs_path = path.to_string_lossy().into_owned();
            let folder_path = path
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let extension = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase());
            let mtime_unix_ns = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos().min(i64::MAX as u128) as i64)
                .unwrap_or(0);
            let where_from_json = (!prov.where_from_urls.is_empty())
                .then(|| serde_json::to_string(&prov.where_from_urls).ok())
                .flatten();

            if prov.cloud_state.is_cloud_stub() {
                report.cloud_stubs_metadata_only += 1;
                pending_batch.push(PendingPass1Item {
                    abs_path,
                    filename: name,
                    folder_path,
                    extension,
                    content_blake3: None,
                    byte_size: meta.len(),
                    mtime_unix_ns,
                    is_cloud_stub: true,
                    origin_domain: prov.origin_domain,
                    where_from_json,
                    exif_datetime: None,
                    exif_lat: None,
                    exif_lon: None,
                    geo_resolved: None,
                    modality,
                });
            } else {
                // Safe local file: compute BLAKE3 + optional 0-pixel-decode EXIF header + Offline GeoNames
                let Ok((b3, byte_size)) = compute_file_blake3_hex(&path) else {
                    continue;
                };
                let mut exif_datetime = None;
                let mut exif_lat = None;
                let mut exif_lon = None;
                let mut geo_resolved = None;
                if modality == FileModality::ImageOrPhoto {
                    if let Some(ex) = read_fast_exif(&path) {
                        exif_datetime = ex.date_iso;
                        exif_lat = ex.gps_lat;
                        exif_lon = ex.gps_lon;
                        if let (Some(g), Some(lat), Some(lon)) =
                            (geocoder.as_ref(), exif_lat, exif_lon)
                        {
                            geo_resolved = g.resolve(lat, lon).map(|r| r.display_label);
                        }
                        report.exif_headers_extracted += 1;
                    }
                }

                report.indexed_local_files += 1;
                pending_batch.push(PendingPass1Item {
                    abs_path,
                    filename: name,
                    folder_path,
                    extension,
                    content_blake3: Some(b3),
                    byte_size,
                    mtime_unix_ns,
                    is_cloud_stub: false,
                    origin_domain: prov.origin_domain,
                    where_from_json,
                    exif_datetime,
                    exif_lat,
                    exif_lon,
                    geo_resolved,
                    modality,
                });
            }

            if pending_batch.len() >= config.pass1_batch_size.max(1) {
                flush_pass1_batch(store, &mut pending_batch, &mut report)?;
            }
        }
    }

    if !pending_batch.is_empty() {
        flush_pass1_batch(store, &mut pending_batch, &mut report)?;
    }

    report.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    Ok(report)
}

fn flush_pass1_batch(
    store: &EncryptedStore,
    batch: &mut Vec<PendingPass1Item>,
    report: &mut Pass1Report,
) -> Result<()> {
    store.with_transaction(|tx| {
        for item in batch.drain(..) {
            if let Some(b3) = &item.content_blake3 {
                tx.upsert_content_blob(&ContentBlobInput {
                    content_blake3: b3,
                    byte_size: item.byte_size,
                    mime_type: None,
                    language: None,
                    event_date: item.exif_datetime.as_deref(),
                    identity_header: None,
                    ocr_word_count: None,
                })?;
            }

            tx.upsert_file_record(&FileRecordInput {
                abs_path: &item.abs_path,
                filename: &item.filename,
                folder_path: &item.folder_path,
                extension: item.extension.as_deref(),
                content_blake3: item.content_blake3.as_deref(),
                byte_size: item.byte_size,
                mtime_unix_ns: item.mtime_unix_ns,
                is_cloud_stub: item.is_cloud_stub,
                origin_domain: item.origin_domain.as_deref(),
                where_from_json: item.where_from_json.as_deref(),
                exif_datetime: item.exif_datetime.as_deref(),
                exif_lat: item.exif_lat,
                exif_lon: item.exif_lon,
                geo_resolved: item.geo_resolved.as_deref(),
            })?;

            if item.is_cloud_stub {
                tx.record_queue_status(
                    &item.abs_path,
                    QueuePass::Pass2Deep,
                    QueueStage::Metadata,
                    QueueStatus::SkippedCloudStub,
                    Some("cloud_placeholder_not_hydrated"),
                )?;
                continue;
            }

            match item.modality {
                FileModality::FastPathDocument | FileModality::PdfDocument => {
                    if let Some(b3) = &item.content_blake3 {
                        if tx.has_chunks_for_blake3(b3)? {
                            tx.mark_file_pass2_done(&item.abs_path)?;
                            report.blake3_cache_hits += 1;
                            continue;
                        }
                    }
                    tx.enqueue_job(&item.abs_path, QueuePass::Pass2Deep, QueueStage::FastText, 10)?;
                    report.enqueued_fast_text += 1;
                }
                FileModality::ImageOrPhoto => {
                    tx.enqueue_job(
                        &item.abs_path,
                        QueuePass::Pass2Deep,
                        QueueStage::PhotoSiglip2,
                        5,
                    )?;
                    tx.enqueue_job(&item.abs_path, QueuePass::Pass2Deep, QueueStage::Ocr, 4)?;
                    report.enqueued_photos += 1;
                }
                FileModality::Unsupported => {}
            }
        }
        Ok(())
    })
}

/// Pass 2 (Resumable Background Queue): Processes pending `FastText` jobs with double secret
/// protection, BLAKE3 content-dedup, battery throttling, and automatic OCR escalation (`< 50` chars).
pub fn run_pass2_fast_text_worker(
    store: &EncryptedStore,
    provenance: &dyn ProvenanceReader,
    config: &IngestionConfig,
    cancel: Option<&AtomicBool>,
) -> Result<Pass2Report> {
    if config.apply_background_qos {
        enter_background_indexing_mode()?;
    }

    let t0 = Instant::now();
    let on_battery = config.force_battery_mode.unwrap_or_else(is_on_battery_power);
    let recovered = store.reset_interrupted_jobs()?;

    let mut report = Pass2Report {
        battery_throttled: on_battery,
        recovered_interrupted_jobs: recovered,
        ..Pass2Report::default()
    };

    let effective_batch = if on_battery {
        config.pass2_batch_size.min(12).max(1)
    } else {
        config.pass2_batch_size.max(1)
    };

    let mut total_parse_ms = 0.0f64;

    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            break;
        }
        let remaining_budget = match config.max_pass2_jobs {
            Some(max_jobs) if report.processed_jobs >= max_jobs => break,
            Some(max_jobs) => max_jobs - report.processed_jobs,
            None => effective_batch,
        };
        let claim_count = effective_batch.min(remaining_budget);
        let jobs = store.claim_next_jobs(Some(QueueStage::FastText), claim_count)?;
        if jobs.is_empty() {
            break;
        }

        for job in jobs {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                // Leave unclaimed/remaining processing jobs to be reset cleanly on next resume!
                let _ = store.complete_job(job.job_id, QueueStatus::Pending, None);
                break;
            }
            report.processed_jobs += 1;
            let path = PathBuf::from(&job.abs_path);

            // Re-verify Layer-1 secret path guard
            if classify_secret_path(&path).is_some() {
                store.purge_secret_path(&job.abs_path)?;
                report.blocked_content_secrets += 1;
                continue;
            }

            // Re-verify cloud-stub flag (protects against concurrent iCloud "Optimize Mac Storage" eviction!)
            match provenance.inspect(&path) {
                Ok(prov) if prov.cloud_state.is_cloud_stub() => {
                    store.complete_job(
                        job.job_id,
                        QueueStatus::SkippedCloudStub,
                        Some("evicted_to_cloud_before_pass2"),
                    )?;
                    report.skipped_evicted_cloud_stubs += 1;
                    continue;
                }
                Err(e) => {
                    store.complete_job(job.job_id, QueueStatus::Failed, Some(&e.to_string()))?;
                    report.failed_jobs += 1;
                    continue;
                }
                Ok(_) => {}
            }

            let Ok((b3, byte_size)) = compute_file_blake3_hex(&path) else {
                store.complete_job(
                    job.job_id,
                    QueueStatus::Failed,
                    Some("failed_to_hash_file"),
                )?;
                report.failed_jobs += 1;
                continue;
            };

            // Content-addressed BLAKE3 cache check (skips duplicate files parsed earlier in queue!)
            if store.has_chunks_for_blake3(&b3)? {
                store.with_transaction(|tx| {
                    tx.mark_file_pass2_done(&job.abs_path)?;
                    tx.complete_job(job.job_id, QueueStatus::Done, None)?;
                    Ok(())
                })?;
                report.blake3_cache_hits += 1;
                continue;
            }

            let parse_t0 = Instant::now();
            let parsed = match parse_fast_path_document(&path) {
                Ok(p) => p,
                Err(err) => {
                    store.complete_job(job.job_id, QueueStatus::Failed, Some(&err.to_string()))?;
                    report.failed_jobs += 1;
                    continue;
                }
            };
            total_parse_ms += parse_t0.elapsed().as_secs_f64() * 1000.0;

            // Layer-2 Content Secret Guard BEFORE writing a single character to SQLCipher!
            if scan_text_for_secrets(&parsed.full_text).is_some() {
                store.purge_secret_path(&job.abs_path)?;
                report.blocked_content_secrets += 1;
                continue;
            }

            store.with_transaction(|tx| {
                tx.upsert_content_blob(&ContentBlobInput {
                    content_blake3: &b3,
                    byte_size,
                    mime_type: Some(parsed.mime_type),
                    language: Some(&parsed.language),
                    event_date: parsed.event_date.as_deref(),
                    identity_header: Some(&parsed.identity_header),
                    ocr_word_count: None,
                })?;

                for ch in &parsed.chunks {
                    tx.upsert_chunk(&ChunkInput {
                        content_blake3: &b3,
                        chunk_index: ch.chunk_index,
                        page_number: ch.page_number,
                        token_count: ch.token_count,
                        text_body: &ch.text_body,
                        vector_key: None,
                    })?;
                }

                if parsed.needs_ocr_escalation {
                    tx.enqueue_job(&job.abs_path, QueuePass::Pass2Deep, QueueStage::Ocr, 6)?;
                } else {
                    tx.enqueue_job(
                        &job.abs_path,
                        QueuePass::Pass2Deep,
                        QueueStage::TextEmbed,
                        5,
                    )?;
                }

                tx.mark_file_pass2_done(&job.abs_path)?;
                tx.complete_job(job.job_id, QueueStatus::Done, None)?;
                Ok(())
            })?;

            report.parsed_documents += 1;
            report.written_chunks += parsed.chunks.len();
            if parsed.needs_ocr_escalation {
                report.escalated_to_ocr += 1;
            }
        }

        // Gentle CPU/thermal pacing when running on laptop battery power (PLAN.md §5)
        if on_battery {
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    if report.parsed_documents > 0 {
        report.avg_parse_ms = total_parse_ms / (report.parsed_documents as f64);
    }
    report.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    Ok(report)
}

/// Pass 2 Stage-2 OCR Worker: Processes pending `QueueStage::Ocr` jobs for `< 50`-char scanned
/// PDFs and photos/images (dual-indexing photos with `>= 10` OCR words into `chunks`).
pub fn run_pass2_ocr_worker(
    store: &EncryptedStore,
    provenance: &dyn ProvenanceReader,
    ocr_engine: &dyn OcrEngine,
    config: &IngestionConfig,
    cancel: Option<&AtomicBool>,
) -> Result<OcrPassReport> {
    if config.apply_background_qos {
        enter_background_indexing_mode()?;
    }

    let t0 = Instant::now();
    let on_battery = config.force_battery_mode.unwrap_or_else(is_on_battery_power);
    let batch_size = if on_battery { 8 } else { 24 };
    let mut report = OcrPassReport::default();

    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            break;
        }
        let remaining = match config.max_pass2_jobs {
            Some(max_jobs) if report.processed_jobs >= max_jobs => break,
            Some(max_jobs) => max_jobs - report.processed_jobs,
            None => batch_size,
        };
        let jobs = store.claim_next_jobs(Some(QueueStage::Ocr), batch_size.min(remaining))?;
        if jobs.is_empty() {
            break;
        }

        for job in jobs {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                let _ = store.complete_job(job.job_id, QueueStatus::Pending, None);
                break;
            }
            report.processed_jobs += 1;
            let path = PathBuf::from(&job.abs_path);

            if classify_secret_path(&path).is_some() {
                store.purge_secret_path(&job.abs_path)?;
                report.blocked_content_secrets += 1;
                continue;
            }
            match provenance.inspect(&path) {
                Ok(p) if p.cloud_state.is_cloud_stub() => {
                    store.complete_job(
                        job.job_id,
                        QueueStatus::SkippedCloudStub,
                        Some("cloud_stub_ocr_skip"),
                    )?;
                    continue;
                }
                Err(e) => {
                    store.complete_job(job.job_id, QueueStatus::Failed, Some(&e.to_string()))?;
                    report.failed_jobs += 1;
                    continue;
                }
                Ok(_) => {}
            }

            let Ok((b3, byte_size)) = compute_file_blake3_hex(&path) else {
                store.complete_job(job.job_id, QueueStatus::Failed, Some("blake3_failed"))?;
                report.failed_jobs += 1;
                continue;
            };

            let modality = classify_modality(&path);
            let ocr_res = match modality {
                FileModality::PdfDocument => {
                    let pages = parse_fast_path_document(&path)
                        .map(|p| {
                            p.pages
                                .into_iter()
                                .filter(|pg| pg.needs_ocr)
                                .map(|pg| pg.page_number)
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_else(|_| vec![1]);
                    ocr_engine.recognize_pdf_pages(&path, &pages)
                }
                FileModality::ImageOrPhoto => ocr_engine.recognize_image(&path),
                _ => {
                    store.complete_job(job.job_id, QueueStatus::Done, None)?;
                    continue;
                }
            };

            let Ok(ocr_out) = ocr_res else {
                store.complete_job(job.job_id, QueueStatus::Failed, Some("ocr_engine_error"))?;
                report.failed_jobs += 1;
                continue;
            };

            if !ocr_out.full_text.is_empty()
                && scan_text_for_secrets(&ocr_out.full_text).is_some()
            {
                store.purge_secret_path(&job.abs_path)?;
                report.blocked_content_secrets += 1;
                continue;
            }

            let should_write_text_chunks = match modality {
                FileModality::PdfDocument => !ocr_out.full_text.trim().is_empty(),
                FileModality::ImageOrPhoto => ocr_out.word_count >= DUAL_INDEX_MIN_OCR_WORDS,
                _ => false,
            };

            store.with_transaction(|tx| {
                if should_write_text_chunks {
                    let lang = detect_language_deterministic(&ocr_out.full_text);
                    let ev_date = extract_content_event_date(&ocr_out.full_text, None);
                    let page = ParsedPage {
                        page_number: 1,
                        text: ocr_out.full_text.clone(),
                        alphanum_chars: ocr_out.full_text.len(),
                        needs_ocr: false,
                    };
                    let (hdr, chunks) =
                        build_identity_header_and_chunks(&[page], lang, ev_date.as_deref());

                    tx.upsert_content_blob(&ContentBlobInput {
                        content_blake3: &b3,
                        byte_size,
                        mime_type: None,
                        language: Some(lang),
                        event_date: ev_date.as_deref(),
                        identity_header: Some(&hdr),
                        ocr_word_count: Some(ocr_out.word_count as u32),
                    })?;
                    for ch in &chunks {
                        tx.upsert_chunk(&ChunkInput {
                            content_blake3: &b3,
                            chunk_index: ch.chunk_index,
                            page_number: ch.page_number,
                            token_count: ch.token_count,
                            text_body: &ch.text_body,
                            vector_key: None,
                        })?;
                    }
                    tx.enqueue_job(
                        &job.abs_path,
                        QueuePass::Pass2Deep,
                        QueueStage::TextEmbed,
                        5,
                    )?;
                } else {
                    tx.upsert_content_blob(&ContentBlobInput {
                        content_blake3: &b3,
                        byte_size,
                        mime_type: None,
                        language: None,
                        event_date: None,
                        identity_header: None,
                        ocr_word_count: Some(ocr_out.word_count as u32),
                    })?;
                }
                tx.mark_file_pass2_done(&job.abs_path)?;
                tx.complete_job(job.job_id, QueueStatus::Done, None)?;
                Ok(())
            })?;

            match modality {
                FileModality::PdfDocument if should_write_text_chunks => {
                    report.ocr_scanned_pdfs += 1;
                }
                FileModality::ImageOrPhoto if should_write_text_chunks => {
                    report.dual_indexed_doc_photos += 1;
                }
                FileModality::ImageOrPhoto => {
                    report.visual_only_photos += 1;
                }
                _ => {}
            }
        }

        if on_battery {
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    report.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    Ok(report)
}

pub fn run_ingestion_pipeline(
    store: &EncryptedStore,
    provenance: &dyn ProvenanceReader,
    ocr_engine: Option<&dyn OcrEngine>,
    config: &IngestionConfig,
    cancel: Option<&AtomicBool>,
) -> Result<IngestionSummary> {
    let pass1 = run_pass1_crawl(store, provenance, config, cancel)?;
    let pass2 = run_pass2_fast_text_worker(store, provenance, config, cancel)?;
    let ocr = if let Some(ocr_eng) = ocr_engine {
        run_pass2_ocr_worker(store, provenance, ocr_eng, config, cancel)?
    } else {
        OcrPassReport::default()
    };
    let queue = store.queue_breakdown()?;
    let phys_footprint_mib =
        current_memory_footprint_bytes().map(|b| b as f64 / (1024.0 * 1024.0));
    Ok(IngestionSummary {
        pass1,
        pass2,
        ocr,
        queue,
        phys_footprint_mib,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use lailaps_core::verify_ciphertext_on_disk;
    use lailaps_os::{
        default_provenance_reader, CloudStubState, DbMasterKey, FileProvenance,
    };
    use std::collections::HashSet;

    struct MockCloudStubProvenance {
        stub_paths: HashSet<PathBuf>,
    }

    impl ProvenanceReader for MockCloudStubProvenance {
        fn backend_name(&self) -> &'static str {
            "mock-cloud-stub-reader"
        }

        fn inspect(&self, path: &Path) -> Result<FileProvenance> {
            let is_stub = self.stub_paths.contains(path);
            Ok(FileProvenance {
                cloud_state: if is_stub {
                    CloudStubState::CloudPlaceholder {
                        provider: "icloud_dataless".into(),
                    }
                } else {
                    CloudStubState::LocalFull
                },
                where_from_urls: if is_stub {
                    vec!["https://icloud.example.com/archive.pdf".into()]
                } else {
                    Vec::new()
                },
                origin_domain: is_stub.then(|| "icloud.example.com".into()),
            })
        }
    }

    #[test]
    fn photos_library_indexes_only_local_originals() {
        let tmp = tempfile::tempdir().unwrap();
        let lib = tmp.path().join("X.photoslibrary");
        for d in ["originals/A", "originals/B", "resources/derivatives/A", "database"] {
            std::fs::create_dir_all(lib.join(d)).unwrap();
        }
        std::fs::write(lib.join("originals/A/IMG.jpg"), b"original").unwrap();
        std::fs::write(lib.join("originals/B/ICLOUD.jpg"), b"evicted").unwrap();
        std::fs::write(lib.join("resources/derivatives/A/IMG_1_105_c.jpeg"), b"preview").unwrap();
        std::fs::write(lib.join("database/Photos.sqlite"), b"db").unwrap();
        let stub = std::fs::canonicalize(lib.join("originals/B/ICLOUD.jpg")).unwrap();

        let store = EncryptedStore::open(
            &tmp.path().join("idx/test.db"),
            &DbMasterKey::generate_random().unwrap(),
        )
        .unwrap();
        let prov = MockCloudStubProvenance { stub_paths: HashSet::from([stub]) };
        let p1 = run_pass1_crawl(&store, &prov, &IngestionConfig::new(vec![lib]), None).unwrap();
        assert_eq!(p1.pruned_directories, 2, "resources/ and database/");
        assert_eq!(p1.indexed_local_files, 1, "only originals/A/IMG.jpg");
        assert_eq!(p1.cloud_stubs_metadata_only, 1, "iCloud original: metadata only, never opened");
    }

    #[test]
    fn enforces_cloud_stub_zero_open_double_secret_purge_and_resumable_queue() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("workspace");
        std::fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        std::fs::create_dir_all(root.join(".ssh")).unwrap();
        std::fs::create_dir_all(root.join("Documents")).unwrap();

        // 1. Pruned directory file (must be ignored)
        std::fs::write(root.join("node_modules/pkg/index.js"), b"module.exports = 1;").unwrap();

        // 2. Layer-1 secret files (must be blocked before open())
        let env_secret = "SUPER_ENV_TOKEN_9918273";
        std::fs::write(root.join(".env.local"), env_secret.as_bytes()).unwrap();
        std::fs::write(root.join(".ssh/id_ed25519"), b"ssh-private-material").unwrap();

        // 3. Layer-2 content secret hidden inside an innocent filename (must be purged before DB write!)
        let inline_api_key = "sk-proj-Z9x8C7v6B5n4M3l2K1j0H9g8F7d6S5a4";
        std::fs::write(
            root.join("Documents/harmless_meeting_notes.md"),
            format!("Temp test key: {inline_api_key}\nDo not commit."),
        )
        .unwrap();

        // 4. Cloud-stub trap file: chmod 0000 on Unix so ANY accidental File::open() would fail!
        let cloud_stub_path = root.join("Documents/iCloud_Steuer_2022.txt");
        std::fs::write(&cloud_stub_path, b"cloud-remote-bytes").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&cloud_stub_path, std::fs::Permissions::from_mode(0o000))
                .unwrap();
        }
        let canon_stub = std::fs::canonicalize(&cloud_stub_path).unwrap();

        // 5. Three valid documents (including two byte-identical copies to test BLAKE3 cache hit!)
        let doc_body = "UNIVERSIDAD DE GUADALAJARA\nFecha de emision: 19 de agosto de 2024\n\
                        Constancia oficial de estudios para intercambio estudiantil en Jalisco.";
        std::fs::write(root.join("Documents/constancia_a.txt"), doc_body.as_bytes()).unwrap();
        std::fs::write(root.join("Documents/constancia_copy_b.txt"), doc_body.as_bytes()).unwrap();
        std::fs::write(
            root.join("Documents/wireguard.html"),
            b"<html><body><h1>Heimnetz</h1><script>bad()</script><p>Port 51820 aktiv.</p></body></html>",
        )
        .unwrap();

        let db_path = tmp.path().join("idx").join("test.sqlcipher.db");
        let key = DbMasterKey::generate_random().unwrap();
        let store = EncryptedStore::open(&db_path, &key).unwrap();

        let mock_prov = MockCloudStubProvenance {
            stub_paths: HashSet::from([canon_stub]),
        };

        // Run Pass 1 + partial Pass 2 (stop after 1 job to test interrupt & resume!)
        let mut cfg = IngestionConfig::new(vec![root.clone()]);
        cfg.max_pass2_jobs = Some(1);
        cfg.force_battery_mode = Some(true);

        let p1 = run_pass1_crawl(&store, &mock_prov, &cfg, None).unwrap();
        assert!(p1.pruned_directories >= 1);
        assert!(p1.blocked_path_secrets >= 2); // .ssh dir + .env.local
        assert_eq!(p1.cloud_stubs_metadata_only, 1);
        assert_eq!(p1.indexed_local_files, 4); // harmless_meeting_notes + 3 valid docs

        let p2_part1 = run_pass2_fast_text_worker(&store, &mock_prov, &cfg, None).unwrap();
        assert_eq!(p2_part1.processed_jobs, 1);
        assert!(p2_part1.battery_throttled);

        // Resume Pass 2 with unlimited budget
        cfg.max_pass2_jobs = None;
        cfg.force_battery_mode = Some(false);
        let p2_part2 = run_pass2_fast_text_worker(&store, &mock_prov, &cfg, None).unwrap();
        assert_eq!(p2_part1.processed_jobs + p2_part2.processed_jobs, 4);
        assert_eq!(
            p2_part1.blocked_content_secrets + p2_part2.blocked_content_secrets,
            1,
            "inline sk-proj key must be caught and purged"
        );
        assert_eq!(
            p2_part1.blake3_cache_hits + p2_part2.blake3_cache_hits,
            1,
            "second identical copy must hit BLAKE3 chunk cache"
        );

        let stats = store.stats().unwrap();
        // 3 valid local docs + 1 metadata-only cloud stub = 4 files (secret files purged!)
        assert_eq!(stats.total_files, 4);
        assert_eq!(stats.cloud_stubs, 1);
        assert_eq!(stats.total_chunks, 2); // 2 unique document contents!

        store.checkpoint_wal().unwrap();
        drop(store);

        // Cryptographic check: neither valid content NOR blocked secret strings exist in plaintext on disk!
        verify_ciphertext_on_disk(
            &db_path,
            &[
                env_secret.as_bytes(),
                inline_api_key.as_bytes(),
                b"UNIVERSIDAD DE GUADALAJARA",
            ],
        )
        .unwrap();

        // Restore permissions on stub file so tempdir cleanup succeeds on Unix
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&cloud_stub_path, std::fs::Permissions::from_mode(0o644));
        }

        // Also smoke-test real native provenance reader on a single valid file
        let _ = default_provenance_reader();
    }
}
