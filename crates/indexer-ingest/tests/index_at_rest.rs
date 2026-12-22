//! FEL-226: the persisted search index must not reveal paths, filenames or text without the key.
//! The thumbnail cache has its own check in `indexer-cli` (`daemon_search`).

use std::path::{Path, PathBuf};

use indexer_core::IndexKey;
use indexer_ingest::{B3FulltextIndex, HybridIndex, HybridMode};

/// Unique strings that occur nowhere else: folder, filename and body text of one document, and the
/// name of its byte-identical copy (stored only in `dup_paths`).
const FOLDER: &str = "Geheimordner_Qwzx";
const FILE_STEM: &str = "kanarienvogel_7f3a";
const COPY_STEM: &str = "zwilling_9c1d";
const BODY_WORDS: [&str; 2] = ["Zaunkoenigfeder", "Quokkaschwanz"];

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn canary_corpus() -> tempfile::TempDir {
    let corpus = tempfile::tempdir().unwrap();
    let dir = corpus.path().join(FOLDER);
    std::fs::create_dir_all(&dir).unwrap();
    let body = format!(
        "Mietvertrag mit {} und {} für die Wohnung.",
        BODY_WORDS[0], BODY_WORDS[1]
    );
    std::fs::write(dir.join(format!("{FILE_STEM}.txt")), &body).unwrap();
    std::fs::write(dir.join(format!("{COPY_STEM}.txt")), &body).unwrap();
    corpus
}

/// Every spelling a canary could be stored in: as typed, lowercased (tokenizer output), and
/// byte-reversed (FST term dictionaries can lay a term's bytes out back to front).
fn needles() -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for s in [FOLDER, FILE_STEM, COPY_STEM, BODY_WORDS[0], BODY_WORDS[1]] {
        for v in [s.to_string(), s.to_lowercase()] {
            out.push(v.as_bytes().to_vec());
            out.push(v.bytes().rev().collect());
        }
    }
    out
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(files_under(&p));
        } else {
            out.push(p);
        }
    }
    out
}

/// Fails with the list of files that give something away without the key.
fn assert_index_reveals_nothing(index_dir: &Path) {
    let mut leaks = Vec::new();
    let files = files_under(index_dir);
    assert!(
        !files.is_empty(),
        "no index files written to {}",
        index_dir.display()
    );
    for f in &files {
        let bytes = std::fs::read(f).unwrap();
        for n in needles() {
            if bytes.windows(n.len()).any(|w| w == n.as_slice()) {
                leaks.push(format!(
                    "{}: contains {:?}",
                    f.display(),
                    String::from_utf8_lossy(&n)
                ));
            }
        }
        // Compressed stores (Tantivy doc store) can hide a canary from the byte scan, so also
        // require that no file is readable as plain JSON.
        if serde_json::from_slice::<serde_json::Value>(&bytes).is_ok() {
            leaks.push(format!("{}: readable JSON", f.display()));
        }
    }
    // A Tantivy directory that opens without a key is readable by anyone with file access.
    for d in std::iter::once(index_dir.to_path_buf()).chain(
        files
            .iter()
            .filter_map(|f| f.parent().map(Path::to_path_buf)),
    ) {
        if d.join("meta.json").exists() && tantivy::Index::open_in_dir(&d).is_ok() {
            leaks.push(format!(
                "{}: Tantivy index opens without a key",
                d.display()
            ));
        }
    }
    leaks.sort();
    leaks.dedup();
    assert!(
        leaks.is_empty(),
        "index at rest leaks:\n  {}",
        leaks.join("\n  ")
    );
}

#[test]
fn b3_index_at_rest_reveals_nothing() {
    let corpus = canary_corpus();
    let store = tempfile::tempdir().unwrap();
    let key = IndexKey::ephemeral().unwrap();
    let file = store.path().join("b3.tantivy");
    let idx = B3FulltextIndex::build_for_corpus(corpus.path(), &workspace(), Some((&file, &key)))
        .unwrap();
    // Sanity: the canary document is really in the index, so a clean scan means "encrypted", not "empty".
    let hit = &idx.search(BODY_WORDS[0], 1).unwrap()[0].filename;
    assert!([format!("{FILE_STEM}.txt"), format!("{COPY_STEM}.txt")].contains(hit));
    assert_index_reveals_nothing(store.path());
}

#[test]
fn hybrid_index_at_rest_reveals_nothing() {
    let ws = workspace();
    if !ws
        .join("models/qwen3-embedding/Qwen3-Embedding-0.6B-Q8_0.gguf")
        .is_file()
    {
        eprintln!("skipping: models not downloaded");
        return;
    }
    let corpus = canary_corpus();
    let store = tempfile::tempdir().unwrap();
    let key = IndexKey::ephemeral().unwrap();
    // The canary folder is the root, so `roots.json` holds it too.
    let root = corpus.path().join(FOLDER);
    HybridIndex::build_for_roots(
        &[root],
        &ws,
        HybridMode::PriorsEvent,
        Some((store.path(), &key)),
    )
    .unwrap();
    // Reopened (with the public calibration), as the daemon does.
    let idx = HybridIndex::open(store.path(), &ws, &key).unwrap();
    let hit = &idx.search(BODY_WORDS[0], 1).unwrap()[0].filename;
    assert!([format!("{FILE_STEM}.txt"), format!("{COPY_STEM}.txt")].contains(hit));
    assert_index_reveals_nothing(store.path());
    assert!(
        HybridIndex::open(store.path(), &ws, &IndexKey::ephemeral().unwrap()).is_err(),
        "opened with another key"
    );
}

#[test]
fn plaintext_index_from_before_fel226_is_deleted_on_open() {
    let store = tempfile::tempdir().unwrap();
    let dir = store.path().join("search-v0");
    std::fs::create_dir_all(dir.join("b3")).unwrap();
    std::fs::write(dir.join("hybrid.json"), b"[]").unwrap();
    let err = HybridIndex::open(&dir, &workspace(), &IndexKey::ephemeral().unwrap())
        .err()
        .unwrap();
    assert!(format!("{err:#}").contains("indexer-pur build"));
    assert!(!dir.exists());
}
