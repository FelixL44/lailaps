mod daemon_search;
mod live_update;
mod setup;

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use indexer_core::{
    compute_blake3_hex, enforce_offline_runtime, verify_all_artifacts, verify_ciphertext_on_disk,
    verify_offline_env, ChunkInput, ContentBlobInput, EncryptedStore, FileRecordInput, IndexKey,
    RuntimePaths, OCR_FAILED_PREFIX, PINNED_ARTIFACTS,
};
use indexer_eval::{
    load_queries_jsonl, render_markdown_report, run_evaluation, CorpusHashIndex, EvalQuery,
    EvalRunConfig, EvalRunReport, FilenameProbeSystem, NullSearchSystem, OracleSearchSystem, RankedFileHit,
    SearchSystem, SplitSelection, SystemCostSummary,
};
use indexer_ingest::{
    run_ingestion_pipeline, B3FulltextIndex, Component, DenseStageConfig, DenseTextIndex, HybridIndex,
    HybridMode, IngestionConfig, SearchOpts,
};
use indexer_ipc::{send_request, serve_local_ipc, DaemonStatus, IpcRequest, IpcResponse};
use indexer_os::{
    current_memory_footprint_bytes, default_fs_watcher, default_keystore, default_ocr_engine,
    default_provenance_reader, enter_background_indexing_mode, DbMasterKey, InMemoryKeystore,
    Keystore, DEFAULT_KEYSTORE_ACCOUNT, DEFAULT_KEYSTORE_SERVICE,
};
use indexer_search::{B2MetadataIndex, OsSearchBaseline, OsSearchMode};
use tokio::sync::watch;

#[derive(Debug, Parser)]
#[command(
    name = "indexer-pur",
    version,
    about = "100% local, cross-platform multimodal file & photo indexer (macOS + Windows)"
)]
struct Cli {
    /// Override workspace / runtime root directory (defaults to repo checkout or local app data).
    #[arg(long, global = true)]
    root: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Build the persistent local search index over your folders. Run again to update it: only new
    /// and changed files are read.
    Build {
        /// One or more folders to index (e.g. `~/Documents ~/Pictures`).
        #[arg(long, num_args = 1.., required_unless_present = "refresh")]
        roots: Vec<PathBuf>,
        /// Read every file again instead of reusing the existing index.
        #[arg(long)]
        full: bool,
        /// Update the existing index over the folders it already has, at background priority (what
        /// a running daemon does after changes).
        #[arg(long, conflicts_with_all = ["roots", "full"])]
        refresh: bool,
    },
    /// Search the local index. Without QUERY: interactive mode (type a hit number to open it).
    Search {
        query: Option<String>,
        /// Number of hits to show.
        #[arg(long, default_value_t = 10)]
        top: usize,
        /// Open hit N (1-based) of QUERY with the default app.
        #[arg(long)]
        open: Option<usize>,
        /// `S6` cross-encoder over the top 5, for comparisons (needs `setup --ceiling`):
        /// `auto` = only when the first stage is unsure.
        #[arg(long, value_enum, default_value_t = RerankArg::Off)]
        rerank: RerankArg,
    },
    /// Download and SHA-256-verify pinned ONNX/GGUF models and offline GeoNames data.
    Setup {
        /// Run strictly offline and verify already-downloaded artifacts against SHA-256 pins.
        #[arg(long)]
        verify_only: bool,
        /// Also fetch the eval-only models (`S1` bge-m3, `S6` reranker, `S7` Qwen3-Embedding-4B; ~5.6 GB).
        #[arg(long)]
        ceiling: bool,
    },
    /// Strictly offline health check of SHA-256 pins, OS adapters, and SQLCipher encryption.
    Verify {
        /// Use an ephemeral in-memory 256-bit key instead of OS Keychain / DPAPI.
        #[arg(long)]
        ephemeral_key: bool,
        /// Emit machine-readable JSON summary.
        #[arg(long)]
        json: bool,
    },
    /// Run the local-only search & indexing daemon (Unix Domain Socket 0600 / Windows Named Pipe).
    Daemon {
        /// Override local IPC socket/pipe path.
        #[arg(long)]
        endpoint: Option<String>,
        /// Use an ephemeral in-memory 256-bit key instead of OS Keychain / DPAPI.
        #[arg(long)]
        ephemeral_key: bool,
        /// Allow starting even if pinned model files have not been fetched yet.
        #[arg(long)]
        allow_missing_models: bool,
    },
    /// Query a running local daemon over Unix Domain Socket / Named Pipe.
    Status {
        /// Override local IPC socket/pipe path.
        #[arg(long)]
        endpoint: Option<String>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Hermetic end-to-end offline self-test (designed for `sandbox-exec (deny network-outbound)`).
    SandboxSelftest {
        /// Assert that the OS sandbox actively blocks outbound TCP sockets (`EPERM` / error).
        #[arg(long)]
        expect_network_blocked: bool,
    },
    /// Run the leak-free evaluation harness against a `.jsonl` query set and corpus directory.
    Eval {
        /// Path to `queries.jsonl` (e.g. `eval/public/queries.jsonl` or `eval/personal/queries.jsonl`).
        #[arg(long)]
        queries: PathBuf,
        /// Root directory of the evaluated file/photo corpus.
        #[arg(long)]
        corpus: PathBuf,
        /// Retrieval stage to evaluate (`b0`–`b3`, `s1`, `s2-1024`, `s2-512`, `s3-doc-vector`, `s3-split-context`, `s4-rrf`, `s4-calibrated`, `s5-mtime`, `s5-priors`, `s5-loo`, `s6-rerank-k5|k10|k20`, `s6-routed-k5|k10`, `oracle`, `null`, `filename-probe`).
        #[arg(long, value_enum, default_value_t = EvalStageArg::B2)]
        stage: EvalStageArg,
        /// Dataset split to evaluate (`dev` by default; `test` is frozen per AGENTS.md Rule 4).
        #[arg(long, value_enum, default_value_t = EvalSplitArg::Dev)]
        split: EvalSplitArg,
        /// Explicit override required to evaluate the frozen `test` split for official ablation runs.
        #[arg(long)]
        unlock_frozen_test_split: bool,
        /// Hybrid stages: use the calibration the product ships with instead of fitting one on the
        /// `dev` queries of this file.
        #[arg(long)]
        shipped_calibration: bool,
        /// Optional dataset label for reports (auto-detected from path if omitted).
        #[arg(long)]
        dataset_name: Option<String>,
        /// Write deterministic Markdown summary report to this path.
        #[arg(long)]
        out_md: Option<PathBuf>,
        /// Write deterministic JSON summary report to this path.
        #[arg(long)]
        out_json: Option<PathBuf>,
    },
    /// Run the throttled, secret-guarded 2-pass ingestion pipeline into SQLCipher.
    Index {
        /// One or more root directories to crawl and index.
        #[arg(long, num_args = 1.., required = true)]
        roots: Vec<PathBuf>,
        /// Optional cap on Pass-2 fast-text jobs (for interrupt/resume testing).
        #[arg(long)]
        max_pass2_jobs: Option<usize>,
        /// Use an ephemeral in-memory 256-bit key and temporary SQLCipher DB (dry-run / benchmark).
        #[arg(long)]
        ephemeral_key: bool,
        /// Emit machine-readable JSON ingestion summary.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum EvalStageArg {
    Null,
    Oracle,
    FilenameProbe,
    B0,
    B1,
    B2,
    B3,
    S1,
    #[value(name = "s2-1024")]
    S2Dim1024,
    #[value(name = "s2-512")]
    S2Dim512,
    S3DocVector,
    S3SplitContext,
    /// `S7` ceiling: `S3-split-context` with Qwen3-Embedding-4B (needs `setup --ceiling`).
    #[value(name = "s7-dense-4b")]
    S7Dense4b,
    /// `S7` ceiling: `s5-priors` with the 4B dense channel.
    #[value(name = "s7-hybrid-4b")]
    S7Hybrid4b,
    /// Leave-one-out on `s5-priors`: builds the index once and writes one report per missing
    /// component next to `--out-json`/`--out-md` (`<name>.S5-no-dense.json`).
    #[value(name = "s5-loo")]
    S5LeaveOneOut,
    S4Rrf,
    S4Calibrated,
    S5Mtime,
    S5Priors,
    #[value(name = "s6-rerank-k5")]
    S6RerankK5,
    #[value(name = "s6-rerank-k10")]
    S6RerankK10,
    #[value(name = "s6-rerank-k20")]
    S6RerankK20,
    #[value(name = "s6-routed-k5")]
    S6RoutedK5,
    #[value(name = "s6-routed-k10")]
    S6RoutedK10,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum EvalSplitArg {
    Dev,
    Test,
    All,
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    // Enforce strict offline environment BEFORE starting any worker threads for every command
    // except explicit `setup` without `--verify-only` (AGENTS.md Rule 2).
    let allows_setup_network = matches!(
        cli.command,
        Commands::Setup {
            verify_only: false,
            ..
        }
    );
    if !allows_setup_network {
        enforce_offline_runtime();
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                tracing_subscriber::EnvFilter::new(
                    // ONNX Runtime load chatter and lopdf font-encoding fallbacks (it recovers via
                    // ToUnicode; OCR covers the rest) are harmless; keep the CLI output readable.
                    "warn,ort=error,lopdf=error,indexer_ingest=info,indexer_pur=info,indexer_core=info,indexer_search=info",
                )
            }),
        )
        .with_target(false)
        .init();

    let paths = match &cli.root {
        Some(r) => RuntimePaths::from_root(r),
        None => RuntimePaths::discover_default(),
    };

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("Failed to initialize Tokio runtime")?;

    rt.block_on(async_main(cli.command, paths))
}

async fn async_main(command: Commands, paths: RuntimePaths) -> Result<()> {
    match command {
        Commands::Build { roots, full, refresh } => run_build_cmd(&paths, &roots, full, refresh),
        Commands::Search { query, top, open, rerank } => run_search_cmd(&paths, query, top, open, rerank).await,
        Commands::Setup { verify_only, ceiling } => {
            if verify_only {
                verify_offline_env()?;
            }
            setup::run_setup(&paths, verify_only, ceiling).await
        }
        Commands::Verify {
            ephemeral_key,
            json,
        } => run_verify(&paths, ephemeral_key, json),
        Commands::Daemon {
            endpoint,
            ephemeral_key,
            allow_missing_models,
        } => run_daemon(&paths, endpoint, ephemeral_key, allow_missing_models).await,
        Commands::Status { endpoint, json } => run_status(&paths, endpoint, json).await,
        Commands::SandboxSelftest {
            expect_network_blocked,
        } => run_sandbox_selftest(&paths, expect_network_blocked).await,
        Commands::Eval {
            queries,
            corpus,
            stage,
            split,
            unlock_frozen_test_split,
            shipped_calibration,
            dataset_name,
            out_md,
            out_json,
        } => run_eval_cmd(
            &paths,
            &queries,
            &corpus,
            stage,
            split,
            unlock_frozen_test_split,
            shipped_calibration,
            dataset_name,
            out_md,
            out_json,
        ),
        Commands::Index {
            roots,
            max_pass2_jobs,
            ephemeral_key,
            json,
        } => run_index_cmd(&paths, roots, max_pass2_jobs, ephemeral_key, json),
    }
}

fn resolve_keystore(ephemeral_key: bool) -> Box<dyn Keystore> {
    if ephemeral_key {
        Box::new(InMemoryKeystore::new())
    } else {
        default_keystore()
    }
}

/// Key for the search index files (FEL-226), derived from the Keychain/DPAPI master key.
fn search_index_key() -> Result<IndexKey> {
    let master = default_keystore().get_or_create_master_key(DEFAULT_KEYSTORE_SERVICE, DEFAULT_KEYSTORE_ACCOUNT)?;
    Ok(IndexKey::derive(&master))
}

/// `--ephemeral-key` is a fresh random key per run, so it also needs a throwaway DB: the real file
/// from an earlier run is encrypted with another key and would fail to open (FEL-234).
/// The returned `TempDir` must outlive the store.
fn open_store(
    paths: &RuntimePaths,
    ephemeral_key: bool,
    master_key: &DbMasterKey,
) -> Result<(EncryptedStore, Option<tempfile::TempDir>)> {
    if !ephemeral_key {
        return Ok((EncryptedStore::open(&paths.sqlcipher_db_path, master_key)?, None));
    }
    let tmp = tempfile::tempdir()?;
    let store = EncryptedStore::open(&tmp.path().join("ephemeral.sqlcipher.db"), master_key)?;
    Ok((store, Some(tmp)))
}

fn run_verify(paths: &RuntimePaths, ephemeral_key: bool, as_json: bool) -> Result<()> {
    verify_offline_env()?;
    let artifacts = verify_all_artifacts(&paths.root_dir)?;
    let verified_count = artifacts.iter().filter(|a| a.status.is_verified()).count();

    let keystore = resolve_keystore(ephemeral_key);
    let fs_watcher = default_fs_watcher();
    let ocr = default_ocr_engine();
    let provenance = default_provenance_reader();

    let master_key =
        keystore.get_or_create_master_key(DEFAULT_KEYSTORE_SERVICE, DEFAULT_KEYSTORE_ACCOUNT)?;
    let (store, _tmp) = open_store(paths, ephemeral_key, &master_key)?;
    let stats = store.stats()?;
    let mem_bytes = current_memory_footprint_bytes();

    if as_json {
        let report = serde_json::json!({
            "hf_hub_offline": std::env::var("HF_HUB_OFFLINE").ok(),
            "artifacts_verified": verified_count,
            "artifacts_total": PINNED_ARTIFACTS.len(),
            "keystore_backend": keystore.backend_name(),
            "fs_watcher_backend": fs_watcher.backend_name(),
            "ocr_backend": ocr.engine_name(),
            "provenance_backend": provenance.backend_name(),
            "memory_footprint_bytes": mem_bytes,
            "store": stats,
        });
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("==> indexer-pur offline verification");
        println!("  HF_HUB_OFFLINE     : 1 (strictly enforced)");
        println!(
            "  Pinned artifacts   : {}/{} verified",
            verified_count,
            PINNED_ARTIFACTS.len()
        );
        println!("  SQLCipher version  : {}", stats.sqlcipher_version);
        println!("  SQLite version     : {}", stats.sqlite_version);
        println!("  Keystore adapter   : {}", keystore.backend_name());
        println!("  FsWatcher adapter  : {}", fs_watcher.backend_name());
        println!("  OcrEngine adapter  : {}", ocr.engine_name());
        println!("  Provenance adapter : {}", provenance.backend_name());
        if let Some(b) = mem_bytes {
            println!(
                "  phys_footprint RAM : {:.2} MiB",
                b as f64 / (1024.0 * 1024.0)
            );
        }
    }

    if verified_count != PINNED_ARTIFACTS.len() {
        bail!(
            "Only {verified_count}/{} pinned artifacts verified. Run `indexer-pur setup` first.",
            PINNED_ARTIFACTS.len()
        );
    }
    Ok(())
}

async fn run_daemon(
    paths: &RuntimePaths,
    endpoint_override: Option<String>,
    ephemeral_key: bool,
    allow_missing_models: bool,
) -> Result<()> {
    verify_offline_env()?;
    let artifacts = verify_all_artifacts(&paths.root_dir)?;
    let verified_count = artifacts.iter().filter(|a| a.status.is_verified()).count();
    if !allow_missing_models && verified_count != PINNED_ARTIFACTS.len() {
        bail!(
            "Refusing to start daemon: {verified_count}/{} pinned artifacts verified. Run `indexer-pur setup`.",
            PINNED_ARTIFACTS.len()
        );
    }

    let keystore = resolve_keystore(ephemeral_key);
    let keystore_name = keystore.backend_name().to_string();
    let fs_watcher_name = default_fs_watcher().backend_name().to_string();
    let ocr_name = default_ocr_engine().engine_name().to_string();
    let provenance_name = default_provenance_reader().backend_name().to_string();

    let master_key =
        keystore.get_or_create_master_key(DEFAULT_KEYSTORE_SERVICE, DEFAULT_KEYSTORE_ACCOUNT)?;
    let (store, _tmp) = open_store(paths, ephemeral_key, &master_key)?;
    let store = Arc::new(Mutex::new(store));

    let endpoint = endpoint_override.unwrap_or_else(|| paths.ipc_endpoint.clone());
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    let ctrl_c_tx = shutdown_tx.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            let _ = ctrl_c_tx.send(true);
        }
    });

    tracing::info!(
        endpoint = %endpoint,
        keystore = %keystore_name,
        artifacts = %format!("{verified_count}/{}", PINNED_ARTIFACTS.len()),
        "indexer-pur local daemon ready (0-network mode)"
    );

    // With --ephemeral-key the index key is throwaway too, so a real index will not open.
    let (search_jobs, search_worker) = daemon_search::spawn_search_worker(
        paths.index_dir.join(SEARCH_INDEX_DIR),
        paths.root_dir.clone(),
        IndexKey::derive(&master_key),
    );
    let update = (!ephemeral_key)
        .then(|| live_update::spawn(paths, SEARCH_INDEX_DIR, IndexKey::derive(&master_key), search_jobs.clone()));
    let stop_jobs = search_jobs.clone();
    let ep_for_status = endpoint.clone();
    let served = serve_local_ipc(&endpoint, shutdown_tx, shutdown_rx, move |req| {
        let store = Arc::clone(&store);
        let search_jobs = search_jobs.clone();
        let ep = ep_for_status.clone();
        let ks = keystore_name.clone();
        let fw = fs_watcher_name.clone();
        let oc = ocr_name.clone();
        let pr = provenance_name.clone();

        async move {
            match req {
                IpcRequest::Ping => IpcResponse::Pong,
                IpcRequest::Status => {
                    let stats = match store.lock() {
                        Ok(g) => match g.stats() {
                            Ok(s) => s,
                            Err(e) => {
                                return IpcResponse::Error {
                                    message: e.to_string(),
                                }
                            }
                        },
                        Err(_) => {
                            return IpcResponse::Error {
                                message: "Store lock poisoned".into(),
                            }
                        }
                    };
                    IpcResponse::Status {
                        status: Box::new(DaemonStatus {
                            version: env!("CARGO_PKG_VERSION").to_string(),
                            pid: std::process::id(),
                            ipc_endpoint: ep,
                            hf_hub_offline: std::env::var("HF_HUB_OFFLINE").as_deref() == Ok("1"),
                            artifacts_verified: verified_count,
                            artifacts_total: PINNED_ARTIFACTS.len(),
                            memory_footprint_bytes: current_memory_footprint_bytes(),
                            keystore_backend: ks,
                            fs_watcher_backend: fw,
                            ocr_backend: oc,
                            provenance_backend: pr,
                            store: stats,
                        }),
                    }
                }
                IpcRequest::Search { query, limit, request_id, scope, disabled_priors } => {
                    let (reply, answer) = tokio::sync::oneshot::channel();
                    let job = daemon_search::SearchJob { query, limit, request_id, scope, disabled_priors, reply };
                    if search_jobs.send(daemon_search::Job::Search(job)).is_err() {
                        return IpcResponse::Error { message: "search worker stopped".into() };
                    }
                    answer.await.unwrap_or_else(|_| IpcResponse::Error { message: "search worker stopped".into() })
                }
                IpcRequest::ListFolders { prefix, limit } => {
                    let (reply, answer) = tokio::sync::oneshot::channel();
                    if search_jobs.send(daemon_search::Job::Folders { prefix, limit, reply }).is_err() {
                        return IpcResponse::Error { message: "search worker stopped".into() };
                    }
                    answer.await.unwrap_or_else(|_| IpcResponse::Error { message: "search worker stopped".into() })
                }
                IpcRequest::Shutdown => IpcResponse::ShuttingDown,
            }
        }
    })
    .await;
    if let Some(update) = update {
        update.stop_for_good();
    }
    // Also after an error: the models must be freed before the process ends.
    let _ = stop_jobs.send(daemon_search::Job::Stop);
    let _ = search_worker.join();
    served
}

async fn run_status(
    paths: &RuntimePaths,
    endpoint_override: Option<String>,
    as_json: bool,
) -> Result<()> {
    verify_offline_env()?;
    let endpoint = endpoint_override.unwrap_or_else(|| paths.ipc_endpoint.clone());
    let resp = send_request(&endpoint, &IpcRequest::Status).await?;
    match resp {
        IpcResponse::Status { status } => {
            if as_json {
                println!("{}", serde_json::to_string_pretty(&status)?);
            } else {
                println!("==> indexer-pur running daemon status");
                println!("  PID                : {}", status.pid);
                println!("  IPC endpoint       : {}", status.ipc_endpoint);
                println!("  HF_HUB_OFFLINE     : {}", status.hf_hub_offline);
                println!(
                    "  Pinned artifacts   : {}/{}",
                    status.artifacts_verified, status.artifacts_total
                );
                println!("  SQLCipher          : {}", status.store.sqlcipher_version);
                println!("  Indexed files      : {}", status.store.total_files);
                if let Some(mem) = status.memory_footprint_bytes {
                    println!(
                        "  phys_footprint RAM : {:.2} MiB",
                        mem as f64 / (1024.0 * 1024.0)
                    );
                }
            }
            Ok(())
        }
        IpcResponse::Error { message } => bail!("Daemon returned error: {message}"),
        other => bail!("Unexpected IPC response: {other:?}"),
    }
}

async fn run_sandbox_selftest(paths: &RuntimePaths, expect_network_blocked: bool) -> Result<()> {
    println!("==> [1/6] Verifying strict offline runtime environment variables...");
    verify_offline_env()?;

    println!("==> [2/6] Verifying all SHA-256-pinned model & GeoNames artifacts offline...");
    let checks = verify_all_artifacts(&paths.root_dir)?;
    for c in &checks {
        if !c.status.is_verified() {
            bail!("Artifact {} failed offline check: {:?}", c.id, c.status);
        }
    }
    println!(
        "          {}/{} pinned artifacts verified.",
        checks.len(),
        PINNED_ARTIFACTS.len()
    );

    println!("==> [3/6] Exercising OS adapters (ProvenanceReader, background QoS, SQLCipher)...");
    enter_background_indexing_mode()?;

    let tmp = tempfile::Builder::new()
        .prefix("idxpur-sbx")
        .tempdir_in("/tmp")
        .or_else(|_| tempfile::tempdir())?;
    let probe_file = tmp.path().join("scan_0034.pdf");
    std::fs::write(&probe_file, b"Certificado Universidad de Guadalajara 2024")?;
    let prov = default_provenance_reader().inspect(&probe_file)?;
    if prov.cloud_state.is_cloud_stub() {
        bail!("Local temp file misclassified as cloud stub!");
    }

    let db_path = tmp.path().join("priv").join("selftest.sqlcipher.db");
    let ks = InMemoryKeystore::new();
    let key = ks.get_or_create_master_key(DEFAULT_KEYSTORE_SERVICE, DEFAULT_KEYSTORE_ACCOUNT)?;
    let secret_marker = "TOP_SECRET_PRIVATE_PATH_GUADALAJARA_99182";
    let cipher_ver = {
        let store = EncryptedStore::open(&db_path, &key)?;
        let ver = store.cipher_version().to_string();
        let b3 = compute_blake3_hex(secret_marker.as_bytes());
        store.upsert_content_blob(&ContentBlobInput {
            content_blake3: &b3,
            byte_size: secret_marker.len() as u64,
            mime_type: Some("application/pdf"),
            language: Some("es"),
            event_date: Some("2024-08-15"),
            identity_header: Some("[es | 2024-08-15 | UDG]"),
            ocr_word_count: Some(12),
        })?;
        store.upsert_file_record(&FileRecordInput {
            abs_path: secret_marker,
            filename: "scan_0034.pdf",
            folder_path: "/Users/Private",
            extension: Some("pdf"),
            content_blake3: Some(&b3),
            byte_size: 42,
            mtime_unix_ns: 1,
            is_cloud_stub: false,
            origin_domain: Some("udg.mx"),
            where_from_json: None,
            exif_datetime: None,
            exif_lat: None,
            exif_lon: None,
            geo_resolved: None,
        })?;
        store.upsert_chunk(&ChunkInput {
            content_blake3: &b3,
            chunk_index: 0,
            page_number: Some(1),
            token_count: 5,
            text_body: secret_marker,
            vector_key: Some(1),
        })?;
        store.checkpoint_wal()?;
        ver
    };
    verify_ciphertext_on_disk(&db_path, &[secret_marker.as_bytes(), b"udg.mx"])?;
    println!("          SQLCipher ({cipher_ver}) AES-256 encryption at rest verified.");

    println!("==> [4/6] Verifying local IPC roundtrip (0600 Unix Domain Socket / Named Pipe)...");
    #[cfg(unix)]
    let endpoint = tmp.path().join("priv").join("ipc.sock").to_string_lossy().into_owned();
    #[cfg(windows)]
    let endpoint = format!(r"\\.\pipe\indexer-pur-selftest-{}", std::process::id());

    let store_arc = Arc::new(Mutex::new(EncryptedStore::open(&db_path, &key)?));
    let (tx, rx) = watch::channel(false);
    let ep_srv = endpoint.clone();
    let srv = tokio::spawn(async move {
        serve_local_ipc(&ep_srv, tx, rx, move |req| {
            let s = Arc::clone(&store_arc);
            async move {
                match req {
                    IpcRequest::Ping => IpcResponse::Pong,
                    IpcRequest::Status => {
                        let stats = s.lock().unwrap().stats().unwrap();
                        IpcResponse::Status {
                            status: Box::new(DaemonStatus {
                                version: env!("CARGO_PKG_VERSION").into(),
                                pid: std::process::id(),
                                ipc_endpoint: "local".into(),
                                hf_hub_offline: true,
                                artifacts_verified: PINNED_ARTIFACTS.len(),
                                artifacts_total: PINNED_ARTIFACTS.len(),
                                memory_footprint_bytes: current_memory_footprint_bytes(),
                                keystore_backend: "in-memory-ephemeral".into(),
                                fs_watcher_backend: default_fs_watcher().backend_name().into(),
                                ocr_backend: default_ocr_engine().engine_name().into(),
                                provenance_backend: default_provenance_reader()
                                    .backend_name()
                                    .into(),
                                store: stats,
                            }),
                        }
                    }
                    _ => IpcResponse::ShuttingDown,
                }
            }
        })
        .await
    });

    for _ in 0..40 {
        if send_request(&endpoint, &IpcRequest::Ping).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let status_resp = send_request(&endpoint, &IpcRequest::Status).await?;
    let IpcResponse::Status { status } = status_resp else {
        bail!("Expected Status response from local IPC daemon");
    };
    let _ = send_request(&endpoint, &IpcRequest::Shutdown).await?;
    srv.await??;

    let mem_mib = status
        .memory_footprint_bytes
        .map(|b| b as f64 / (1024.0 * 1024.0))
        .unwrap_or(0.0);
    println!(
        "          Local IPC roundtrip OK (files={}, phys_footprint={:.2} MiB).",
        status.store.total_files, mem_mib
    );

    println!("==> [5/6] Checking outbound network isolation...");
    if expect_network_blocked {
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 443);
        match TcpStream::connect_timeout(&addr, Duration::from_millis(400)) {
            Ok(_) => bail!(
                "Expected outbound TCP connection to be kernel-blocked by sandbox-exec, but it succeeded!"
            ),
            Err(e) => {
                println!(
                    "          Outbound network blocked by kernel sandbox as expected ({e})."
                );
            }
        }
    } else {
        println!("          Skipped active outbound socket probe (pass --expect-network-blocked under sandbox-exec).");
    }

    println!("==> [6/6] Indexing and searching a small synthetic corpus with the real models...");
    selftest_search(paths, tmp.path())?;

    println!("==> SANDBOX SELFTEST PASSED.");
    Ok(())
}

/// Builds, reopens and searches an index below `tmp`. The queries share no word with the files, so
/// only the text and image models can find them.
fn selftest_search(paths: &RuntimePaths, tmp: &std::path::Path) -> Result<()> {
    let (corpus, index) = (tmp.join("corpus"), tmp.join("index"));
    std::fs::create_dir(&corpus)?;
    std::fs::create_dir(&index)?;
    std::fs::write(corpus.join("notiz_1.txt"), "Mietvertrag Wohnung Lissabon, Kaution 1200 Euro")?;
    std::fs::write(corpus.join("notiz_2.txt"), "Apfelkuchen mit Zimt und Streuseln backen")?;
    // The app icon stands in for a photo: a white magnifying glass on blue, without text.
    std::fs::write(corpus.join("bild_1.png"), include_bytes!("../../indexer-app/icons/icon.png"))?;

    let key = IndexKey::ephemeral()?;
    HybridIndex::build_for_roots(&[corpus], &paths.root_dir, HybridMode::PriorsEvent, Some((&index, &key)))?;
    let idx = HybridIndex::open(&index, &paths.root_dir, &key)?;
    for (query, expected) in [("lease contract Lisbon flat", "notiz_1.txt"), ("a magnifying glass", "bild_1.png")] {
        let hits = idx.search(query, 3)?;
        let found = hits.first().map(|h| h.filename.as_str());
        anyhow::ensure!(found == Some(expected), "Search for '{query}' returned {found:?} first instead of {expected}");
        println!("          '{query}' -> {expected}");
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_eval_cmd(
    paths: &RuntimePaths,
    queries_path: &PathBuf,
    corpus_dir: &PathBuf,
    stage: EvalStageArg,
    split: EvalSplitArg,
    unlock_frozen_test_split: bool,
    shipped_calibration: bool,
    dataset_name_override: Option<String>,
    out_md: Option<PathBuf>,
    out_json: Option<PathBuf>,
) -> Result<()> {
    verify_offline_env()?;

    let queries = load_queries_jsonl(queries_path)?;
    let corpus = CorpusHashIndex::scan_root(corpus_dir)?;
    let is_hybrid = matches!(
        stage,
        EvalStageArg::S4Rrf
            | EvalStageArg::S4Calibrated
            | EvalStageArg::S5Mtime
            | EvalStageArg::S5Priors
            | EvalStageArg::S5LeaveOneOut
            | EvalStageArg::S6RerankK5
            | EvalStageArg::S6RerankK10
            | EvalStageArg::S6RerankK20
            | EvalStageArg::S6RoutedK5
            | EvalStageArg::S6RoutedK10
            | EvalStageArg::S7Hybrid4b
    );
    if !is_hybrid && queries.iter().any(|q| !q.scope.is_empty()) {
        bail!("Queries with a `scope` (FEL-230) are only supported by the hybrid stages s4–s7");
    }

    let dataset_name = dataset_name_override.unwrap_or_else(|| {
        if queries_path.to_string_lossy().contains("personal") {
            "personal".to_string()
        } else {
            "public".to_string()
        }
    });

    let split_sel = match split {
        EvalSplitArg::Dev => SplitSelection::DevOnly,
        EvalSplitArg::Test => SplitSelection::TestOnly,
        EvalSplitArg::All => SplitSelection::All,
    };

    let cfg = EvalRunConfig {
        dataset_name,
        split: split_sel,
        unlock_frozen_test_split,
        audit_log_path: Some(paths.index_dir.join("test_split_audit.log")),
        top_k: 20,
    };

    // Empty = keep the shipped calibration.
    let fit_on: &[EvalQuery] = if shipped_calibration { &[] } else { &queries };
    let system_box: Box<dyn SearchSystem + '_> = match stage {
        EvalStageArg::Null => Box::new(NullSearchSystem),
        EvalStageArg::Oracle => Box::new(OracleSearchSystem { corpus: &corpus }),
        EvalStageArg::FilenameProbe => Box::new(FilenameProbeSystem { corpus: &corpus }),
        EvalStageArg::B0 => Box::new(OsBaselineAdapter(OsSearchBaseline::new(
            corpus_dir,
            OsSearchMode::Raw,
        )?)),
        EvalStageArg::B1 => Box::new(OsBaselineAdapter(OsSearchBaseline::new(
            corpus_dir,
            OsSearchMode::Fair,
        )?)),
        EvalStageArg::B2 => Box::new(B2BaselineAdapter(B2MetadataIndex::build_for_corpus(corpus_dir)?)),
        EvalStageArg::B3 => Box::new(B3BaselineAdapter(B3FulltextIndex::build_for_corpus(
            corpus_dir,
            &paths.root_dir,
            None,
        )?)),
        EvalStageArg::S1 => dense_stage(corpus_dir, paths, DenseStageConfig::S1_BGE_M3)?,
        EvalStageArg::S2Dim1024 => dense_stage(corpus_dir, paths, DenseStageConfig::S2_QWEN3_1024)?,
        EvalStageArg::S2Dim512 => dense_stage(corpus_dir, paths, DenseStageConfig::S2_QWEN3_512)?,
        EvalStageArg::S3DocVector => dense_stage(corpus_dir, paths, DenseStageConfig::S3_DOC_VECTOR)?,
        EvalStageArg::S7Dense4b => dense_stage(corpus_dir, paths, DenseStageConfig::S7_QWEN3_4B)?,
        EvalStageArg::S7Hybrid4b => {
            hybrid_stage(corpus_dir, paths, HybridMode::Ceiling4b, fit_on, out_json.as_ref())?
        }
        EvalStageArg::S3SplitContext => {
            dense_stage(corpus_dir, paths, DenseStageConfig::S3_SPLIT_CONTEXT)?
        }
        EvalStageArg::S4Rrf => hybrid_stage(corpus_dir, paths, HybridMode::Rrf, fit_on, out_json.as_ref())?,
        EvalStageArg::S4Calibrated => {
            hybrid_stage(corpus_dir, paths, HybridMode::Calibrated, fit_on, out_json.as_ref())?
        }
        EvalStageArg::S5Mtime => {
            hybrid_stage(corpus_dir, paths, HybridMode::PriorsMtime, fit_on, out_json.as_ref())?
        }
        EvalStageArg::S5Priors => {
            hybrid_stage(corpus_dir, paths, HybridMode::PriorsEvent, fit_on, out_json.as_ref())?
        }
        EvalStageArg::S5LeaveOneOut => {
            let mut sys = hybrid_adapter(corpus_dir, paths, HybridMode::PriorsEvent, fit_on, out_json.as_ref())?;
            for c in std::iter::once(None).chain(Component::ALL.map(Some)) {
                sys.0.leave_out(c);
                let name = |p: &Option<PathBuf>, ext: &str| {
                    p.as_ref().map(|p| c.map_or(p.clone(), |c| p.with_extension(format!("{}.{ext}", c.stage_id()))))
                };
                let report = run_evaluation(&sys, &queries, &corpus, &cfg)?;
                write_report(&report, name(&out_md, "md"), name(&out_json, "json"))?;
            }
            return Ok(());
        }
        EvalStageArg::S6RerankK5
        | EvalStageArg::S6RerankK10
        | EvalStageArg::S6RerankK20
        | EvalStageArg::S6RoutedK5
        | EvalStageArg::S6RoutedK10 => {
            let (depth, routed) = match stage {
                EvalStageArg::S6RerankK5 => (5, false),
                EvalStageArg::S6RerankK10 => (10, false),
                EvalStageArg::S6RerankK20 => (20, false),
                EvalStageArg::S6RoutedK5 => (5, true),
                _ => (10, true),
            };
            hybrid_stage(corpus_dir, paths, HybridMode::Rerank { depth, routed }, fit_on, out_json.as_ref())?
        }
    };

    let report = run_evaluation(system_box.as_ref(), &queries, &corpus, &cfg)?;
    write_report(&report, out_md, out_json)
}

fn write_report(report: &EvalRunReport, out_md: Option<PathBuf>, out_json: Option<PathBuf>) -> Result<()> {
    let md = render_markdown_report(report);
    print!("{md}");

    if let Some(md_path) = out_md {
        if let Some(p) = md_path.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(&md_path, &md)?;
    }
    if let Some(json_path) = out_json {
        if let Some(p) = json_path.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(&json_path, serde_json::to_string_pretty(report)?)?;
    }

    Ok(())
}

struct OsBaselineAdapter(OsSearchBaseline);

impl SearchSystem for OsBaselineAdapter {
    fn stage_id(&self) -> &str {
        self.0.stage_id()
    }

    fn search(&self, query: &EvalQuery, top_k: usize) -> Result<Vec<RankedFileHit>> {
        let paths = self.0.search(&query.query, top_k)?;
        Ok(paths.into_iter().map(RankedFileHit::FilePath).collect())
    }
}

struct B2BaselineAdapter(B2MetadataIndex);

impl SearchSystem for B2BaselineAdapter {
    fn stage_id(&self) -> &str {
        "B2-metadata-bm25"
    }

    fn search(&self, query: &EvalQuery, top_k: usize) -> Result<Vec<RankedFileHit>> {
        let hits = self.0.search(&query.query, top_k)?;
        Ok(hits
            .into_iter()
            .map(|h| RankedFileHit::ContentBlake3(h.content_blake3))
            .collect())
    }

    fn system_cost_override(&self) -> Option<SystemCostSummary> {
        let m = self.0.build_metrics();
        Some(SystemCostSummary {
            phys_footprint_mib: None,
            resident_mib: None,
            peak_index_ram_mib: m.peak_ram_mib,
            index_disk_mib: Some(m.index_disk_bytes as f64 / (1024.0 * 1024.0)),
            kb_per_file: Some(m.kb_per_file),
            corpus_files: m.indexed_files,
            docs_per_min: Some(m.docs_per_min),
            photos_per_min: m.photos_per_min,
        })
    }
}

struct B3BaselineAdapter(B3FulltextIndex);

impl SearchSystem for B3BaselineAdapter {
    fn stage_id(&self) -> &str {
        "B3-fulltext-bm25f"
    }

    fn search(&self, query: &EvalQuery, top_k: usize) -> Result<Vec<RankedFileHit>> {
        let hits = self.0.search(&query.query, top_k)?;
        Ok(hits
            .into_iter()
            .map(|h| RankedFileHit::ContentBlake3(h.content_blake3))
            .collect())
    }

    fn system_cost_override(&self) -> Option<SystemCostSummary> {
        let m = self.0.build_metrics();
        Some(SystemCostSummary {
            phys_footprint_mib: None,
            resident_mib: None,
            peak_index_ram_mib: m.peak_ram_mib,
            index_disk_mib: Some(m.index_disk_bytes as f64 / (1024.0 * 1024.0)),
            kb_per_file: Some(m.kb_per_file),
            corpus_files: m.indexed_files,
            docs_per_min: Some(m.docs_per_min),
            photos_per_min: m.photos_per_min,
        })
    }
}

fn dense_stage(
    corpus_dir: &std::path::Path,
    paths: &RuntimePaths,
    cfg: DenseStageConfig,
) -> Result<Box<dyn SearchSystem>> {
    Ok(Box::new(DenseAdapter(DenseTextIndex::build_for_corpus(
        corpus_dir,
        &paths.root_dir,
        cfg,
    )?)))
}

fn hybrid_stage(
    corpus_dir: &std::path::Path,
    paths: &RuntimePaths,
    mode: HybridMode,
    queries: &[EvalQuery],
    out_json: Option<&PathBuf>,
) -> Result<Box<dyn SearchSystem>> {
    Ok(Box::new(hybrid_adapter(corpus_dir, paths, mode, queries, out_json)?))
}

fn hybrid_adapter(
    corpus_dir: &std::path::Path,
    paths: &RuntimePaths,
    mode: HybridMode,
    queries: &[EvalQuery],
    out_json: Option<&PathBuf>,
) -> Result<HybridAdapter> {
    let mut idx = HybridIndex::build_for_corpus(corpus_dir, &paths.root_dir, mode)?;
    if queries.is_empty() {
        idx.use_shipped_calibration();
    } else if mode.needs_calibration() {
        // Always fit on `dev` only, whatever split is evaluated, so `test` never leaks into tuning.
        let dev: Vec<(String, std::collections::HashSet<String>)> = queries
            .iter()
            .filter(|q| q.split == indexer_eval::EvalSplit::Dev)
            .map(|q| {
                let rel = q
                    .qrels
                    .iter()
                    .filter(|r| r.grade >= 1)
                    .map(|r| r.content_blake3.clone())
                    .collect();
                (q.query.clone(), rel)
            })
            .collect();
        let cal = idx.fit_calibration(&dev)?;
        // Aggregate Platt parameters only (no queries, paths or hashes).
        if let Some(p) = out_json {
            std::fs::write(p.with_extension("calibration.json"), serde_json::to_string_pretty(cal)?)?;
        }
    }
    Ok(HybridAdapter(idx, std::fs::canonicalize(corpus_dir)?))
}

/// The index plus the canonical corpus root that relative query scopes resolve against.
struct HybridAdapter(HybridIndex, PathBuf);

impl SearchSystem for HybridAdapter {
    fn stage_id(&self) -> &str {
        self.0.stage_id()
    }

    fn search(&self, query: &EvalQuery, top_k: usize) -> Result<Vec<RankedFileHit>> {
        let scope: Vec<PathBuf> = query.scope.iter().map(|s| self.1.join(s)).collect();
        let hits = self.0.search_detailed(&query.query, top_k, SearchOpts::default(), &scope)?;
        Ok(hits
            .into_iter()
            .map(|h| RankedFileHit::ContentBlake3(h.hit.content_blake3))
            .collect())
    }

    fn system_cost_override(&self) -> Option<SystemCostSummary> {
        let m = self.0.build_metrics();
        Some(SystemCostSummary {
            phys_footprint_mib: None,
            resident_mib: None,
            peak_index_ram_mib: m.peak_ram_mib,
            index_disk_mib: Some(m.index_disk_bytes as f64 / (1024.0 * 1024.0)),
            kb_per_file: Some(m.kb_per_file),
            corpus_files: m.indexed_files,
            docs_per_min: Some(m.text_docs_per_min),
            photos_per_min: Some(m.photos_per_min),
        })
    }
}

struct DenseAdapter(DenseTextIndex);

impl SearchSystem for DenseAdapter {
    fn stage_id(&self) -> &str {
        self.0.stage_id()
    }

    fn search(&self, query: &EvalQuery, top_k: usize) -> Result<Vec<RankedFileHit>> {
        let hits = self.0.search(&query.query, top_k)?;
        Ok(hits
            .into_iter()
            .map(|h| RankedFileHit::ContentBlake3(h.content_blake3))
            .collect())
    }

    fn system_cost_override(&self) -> Option<SystemCostSummary> {
        let m = self.0.build_metrics();
        Some(SystemCostSummary {
            phys_footprint_mib: None,
            resident_mib: None,
            peak_index_ram_mib: m.peak_ram_mib,
            index_disk_mib: Some(m.index_disk_bytes as f64 / (1024.0 * 1024.0)),
            kb_per_file: Some(m.kb_per_file),
            corpus_files: m.embedded_docs,
            docs_per_min: Some(m.docs_per_min),
            photos_per_min: None,
        })
    }
}

const SEARCH_INDEX_DIR: &str = "search-v0";

fn run_build_cmd(paths: &RuntimePaths, roots: &[PathBuf], full: bool, refresh: bool) -> Result<()> {
    verify_offline_env()?;
    paths.ensure_private_index_dir()?;
    // Two builds would write the same folder. The OS drops the lock when the process ends.
    let lock = std::fs::File::create(paths.index_dir.join("build.lock"))?;
    if lock.try_lock().is_err() {
        bail!("Another build is already running for this index");
    }
    let key = search_index_key()?;
    let stored_roots;
    let roots = if refresh {
        indexer_os::enter_background_indexing_mode()?;
        stored_roots = HybridIndex::read_roots(&paths.index_dir.join(SEARCH_INDEX_DIR), &key)?;
        stored_roots.as_slice()
    } else {
        roots
    };
    for r in roots {
        // A refresh keeps the files of a folder that is gone for now (unplugged or network drive).
        anyhow::ensure!(refresh || r.is_dir(), "Not a folder: {}", r.display());
    }
    // Build into a sibling dir and swap at the end, so an aborted build never leaves a half index.
    let final_dir = paths.index_dir.join(SEARCH_INDEX_DIR);
    let tmp_dir = paths.index_dir.join(format!("{SEARCH_INDEX_DIR}.building"));
    let old_dir = paths.index_dir.join(format!("{SEARCH_INDEX_DIR}.old"));
    for d in [&tmp_dir, &old_dir] {
        if d.exists() {
            std::fs::remove_dir_all(d)?;
        }
    }
    std::fs::create_dir_all(&tmp_dir)?;
    println!("Indexing {} folder(s) – 100 % local; this can take a while for large photo folders …", roots.len());
    let previous = if full { &tmp_dir } else { &final_dir }; // the empty new folder: nothing to reuse
    let Some(idx) =
        HybridIndex::update(previous, roots, &paths.root_dir, HybridMode::PriorsEvent, (&tmp_dir, &key))?
    else {
        std::fs::remove_dir_all(&tmp_dir)?;
        println!("Nothing changed, the index is up to date.");
        print_ocr_failures(HybridIndex::read_metrics(&final_dir, &key)?.ocr_failures);
        return Ok(());
    };
    let m = idx.build_metrics().clone();
    drop(idx);
    // Thumbnails are named by content, so they stay valid.
    if final_dir.join("thumbs").is_dir() {
        std::fs::rename(final_dir.join("thumbs"), tmp_dir.join("thumbs"))?;
    }
    if final_dir.exists() {
        std::fs::rename(&final_dir, &old_dir)?;
    }
    std::fs::rename(&tmp_dir, &final_dir)?;
    if old_dir.exists() {
        std::fs::remove_dir_all(&old_dir)?;
    }
    println!(
        "Done in {:.0} s: {} files ({} photos with visual vectors), index {:.1} MiB in {}",
        m.elapsed_secs,
        m.indexed_files,
        m.photos_embedded,
        m.index_disk_bytes as f64 / 1048576.0,
        final_dir.display()
    );
    print_ocr_failures(m.ocr_failures);
    Ok(())
}

/// Only the count: file names are private.
fn print_ocr_failures(n: usize) {
    if n > 0 {
        println!("{OCR_FAILED_PREFIX}{n} image(s)/PDF(s): not findable by their scanned text. `build --full` tries again.");
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum RerankArg {
    Off,
    Auto,
    Always,
}

async fn run_search_cmd(
    paths: &RuntimePaths,
    query: Option<String>,
    top: usize,
    open: Option<usize>,
    rerank: RerankArg,
) -> Result<()> {
    verify_offline_env()?;
    let t = std::time::Instant::now();
    // A running daemon answers warm (~75 ms) instead of loading index + models per call. It
    // has no reranker (FEL-242), so `--rerank` stays in-process.
    let daemon = rerank == RerankArg::Off
        && matches!(send_request(&paths.ipc_endpoint, &IpcRequest::Ping).await, Ok(IpcResponse::Pong));
    let local = if daemon {
        None
    } else {
        let mut idx = HybridIndex::open(&paths.index_dir.join(SEARCH_INDEX_DIR), &paths.root_dir, &search_index_key()?)?;
        if rerank != RerankArg::Off {
            idx.enable_rerank(&paths.root_dir, 5, rerank == RerankArg::Auto)?;
        }
        Some(idx)
    };
    let load_ms = t.elapsed().as_millis();

    if let Some(q) = query {
        let hits = search_and_print(paths, local.as_ref(), &q, top).await?;
        if let Some(n) = open {
            open_with_default_app(hits.get(n.wrapping_sub(1)).context("--open: no such hit")?)?;
        }
        return Ok(());
    }

    let via = if daemon { "Using the running daemon." } else { &format!("Index loaded in {load_ms} ms.") };
    println!("{via} Type a query, a hit number to open it, or `q` to quit.");
    let mut last: Vec<PathBuf> = Vec::new();
    let mut line = String::new();
    loop {
        print!("search> ");
        std::io::Write::flush(&mut std::io::stdout())?;
        line.clear();
        if std::io::stdin().read_line(&mut line)? == 0 {
            break;
        }
        let input = line.trim();
        match input {
            "" => continue,
            "q" | "quit" | "exit" => break,
            _ => {
                if let Ok(n) = input.parse::<usize>() {
                    match last.get(n.wrapping_sub(1)) {
                        Some(p) => open_with_default_app(p)?,
                        None => println!("no hit #{n}"),
                    }
                } else {
                    last = search_and_print(paths, local.as_ref(), input, top).await?;
                }
            }
        }
    }
    Ok(())
}

/// One query against the in-process index (`local`) or else the daemon; prints the hits and
/// returns their paths for `--open` / opening by number.
async fn search_and_print(
    paths: &RuntimePaths,
    local: Option<&HybridIndex>,
    q: &str,
    top: usize,
) -> Result<Vec<PathBuf>> {
    let t = std::time::Instant::now();
    let hits: Vec<(PathBuf, String, String, Option<String>)> = match local {
        Some(idx) => idx
            .search_detailed(q, top, SearchOpts::default(), &[])?
            .into_iter()
            .map(|d| (d.hit.abs_path.clone(), daemon_search::display_name(&d.hit), d.hit.badge, d.snippet))
            .collect(),
        None => {
            let req = IpcRequest::Search {
                query: q.to_string(),
                limit: top,
                request_id: 0,
                scope: Vec::new(),
                disabled_priors: Vec::new(),
            };
            match send_request(&paths.ipc_endpoint, &req).await? {
                IpcResponse::SearchResults { hits, .. } => {
                    hits.into_iter().map(|h| (h.abs_path.into(), h.filename, h.badge, h.snippet)).collect()
                }
                IpcResponse::Error { message } => bail!("daemon: {message}"),
                other => bail!("daemon: unexpected answer {other:?}"),
            }
        }
    };
    for (i, (path, name, badge, snippet)) in hits.iter().enumerate() {
        let folder = path.parent().map(|p| p.display().to_string()).unwrap_or_default();
        println!("{:>2}. {name}  [{badge}]\n    {folder}", i + 1);
        if let Some(s) = snippet {
            println!("    {s}");
        }
    }
    if hits.is_empty() {
        println!("(no hits)");
    }
    println!("    — {} ms{}", t.elapsed().as_millis(), if local.is_none() { " (daemon)" } else { "" });
    Ok(hits.into_iter().map(|h| h.0).collect())
}

/// Opens a file with the OS default app (local process launch, no network).
fn open_with_default_app(path: &std::path::Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(target_os = "windows")]
    let cmd = "explorer";
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let cmd = "xdg-open";
    std::process::Command::new(cmd)
        .arg(path)
        .spawn()
        .with_context(|| format!("Failed to open {}", path.display()))?;
    Ok(())
}

fn run_index_cmd(
    paths: &RuntimePaths,
    roots: Vec<PathBuf>,
    max_pass2_jobs: Option<usize>,
    ephemeral_key: bool,
    as_json: bool,
) -> Result<()> {
    verify_offline_env()?;

    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let cancel_signal = Arc::clone(&cancel);
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            cancel_signal.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    });

    let keystore = resolve_keystore(ephemeral_key);
    let master_key =
        keystore.get_or_create_master_key(DEFAULT_KEYSTORE_SERVICE, DEFAULT_KEYSTORE_ACCOUNT)?;
    let (store, _tmp) = open_store(paths, ephemeral_key, &master_key)?;
    let provenance = default_provenance_reader();
    let ocr_engine = default_ocr_engine();

    let mut cfg = IngestionConfig::new(roots);
    cfg.workspace_root = Some(paths.root_dir.clone());
    cfg.max_pass2_jobs = max_pass2_jobs;

    let summary = run_ingestion_pipeline(
        &store,
        provenance.as_ref(),
        Some(ocr_engine.as_ref()),
        &cfg,
        Some(&cancel),
    )?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&summary)?);
    } else {
        println!("==> indexer-pur 2-Pass Ingestion Summary");
        println!(
            "  Pass 1 crawl       : {:.1} ms ({} local files, {} cloud stubs, {} EXIF headers, {} path secrets blocked, {} dirs pruned)",
            summary.pass1.elapsed_ms,
            summary.pass1.indexed_local_files,
            summary.pass1.cloud_stubs_metadata_only,
            summary.pass1.exif_headers_extracted,
            summary.pass1.blocked_path_secrets,
            summary.pass1.pruned_directories,
        );
        println!(
            "  Pass 2 fast-text   : {:.1} ms ({} parsed @ {:.2} ms/doc, {} chunks, {} escalated to OCR, {} content secrets purged, {} BLAKE3 cache hits, battery_throttled={})",
            summary.pass2.elapsed_ms,
            summary.pass2.parsed_documents,
            summary.pass2.avg_parse_ms,
            summary.pass2.written_chunks,
            summary.pass2.escalated_to_ocr,
            summary.pass2.blocked_content_secrets,
            summary.pass2.blake3_cache_hits,
            summary.pass2.battery_throttled,
        );
        println!(
            "  Pass 2 native OCR  : {:.1} ms ({} jobs: {} scanned PDFs, {} dual-indexed doc photos, {} visual-only photos)",
            summary.ocr.elapsed_ms,
            summary.ocr.processed_jobs,
            summary.ocr.ocr_scanned_pdfs,
            summary.ocr.dual_indexed_doc_photos,
            summary.ocr.visual_only_photos,
        );
        println!(
            "  Queue status       : done={}, pending={} (SigLIP2/TextEmbed), skipped_cloud_stub={}, failed={}",
            summary.queue.done,
            summary.queue.pending,
            summary.queue.skipped_cloud_stub,
            summary.queue.failed,
        );
        if let Some(ram) = summary.phys_footprint_mib {
            println!("  phys_footprint RAM : {:.2} MiB", ram);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ephemeral_key_restarts_with_a_fresh_db() {
        let root = tempfile::tempdir().unwrap();
        let paths = RuntimePaths::from_root(root.path());
        // Two daemon starts = two different random keys.
        let first = DbMasterKey::generate_random().unwrap();
        let second = DbMasterKey::generate_random().unwrap();

        let (_s1, _t1) = open_store(&paths, true, &first).unwrap();
        let (_s2, _t2) = open_store(&paths, true, &second).unwrap();
        assert!(!paths.sqlcipher_db_path.exists(), "ephemeral run must not touch the real DB");

        // The bug this guards against: the persistent file rejects a second, different key.
        drop(open_store(&paths, false, &first).unwrap());
        assert!(open_store(&paths, false, &second).is_err());
    }
}
