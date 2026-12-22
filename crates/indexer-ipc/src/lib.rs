//! Local-only IPC transport for `indexer-pur` (AGENTS.md Rule 2 & PLAN.md §6).
//!
//! - **macOS / Unix:** Unix Domain Socket (`0600` permissions inside a `0700` directory)
//! - **Windows:** Local Named Pipe (`\\.\pipe\indexer-pur-<user>`) with `reject_remote_clients(true)`,
//!   a DACL for the current user only, and a client check that the server runs as that user
//!
//! Zero TCP/IP or network listeners exist in this crate.

use std::future::Future;
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use indexer_core::StoreStats;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::watch;

const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;

/// Wire contract shared with the search UI (`ui/`). `ui/fixtures/ipc-v2.json` holds one example of
/// every message the UI sends or reads; `fixture_matches_contract` keeps it in sync with these types.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcRequest {
    Ping,
    Status,
    Search {
        query: String,
        limit: usize,
        /// Echoed in the answer so the UI can drop answers to queries the user has already typed past.
        #[serde(default)]
        request_id: u64,
        /// `false`: instant stage without the S6 reranker; `true`: refined stage after a typing pause.
        #[serde(default)]
        rerank: bool,
        /// Absolute folder paths (subfolders included). A hard filter, unlike the soft time/type priors.
        /// With an empty `query`, the answer is the newest files in these folders.
        #[serde(default)]
        scope: Vec<String>,
        /// `QueryPriorDto::key`s from an earlier answer that the user switched off.
        #[serde(default)]
        disabled_priors: Vec<String>,
    },
    /// Indexed folders for the `/` picker. `prefix` matches the last path segments (`Fotos/20` → `…/Fotos/2019`).
    ListFolders { prefix: String, limit: usize },
    Shutdown,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchStage {
    #[default]
    Fast,
    Refined,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HitModality {
    Photo,
    Pdf,
    Document,
    Spreadsheet,
    Slides,
    #[default]
    Other,
}

/// Which signal put a hit on the list; the UI shows these as "Gefunden über" chips.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasonKind {
    Filename,
    Folder,
    Text,
    Ocr,
    ImageContent,
    Place,
    Date,
    Modality,
    Provenance,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HitReasonDto {
    pub kind: ReasonKind,
    /// Display text rendered by the daemon, like `badge` (e.g. `Text S. 1`, `Ort Bariloche`).
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHitDto {
    pub abs_path: String,
    /// For display: the file name, or place and date for a photo inside an Apple Photos library.
    pub filename: String,
    pub score: f32,
    pub badge: String,
    pub snippet: Option<String>,
    #[serde(default)]
    pub modality: HitModality,
    /// `YYYY-MM-DD`: EXIF capture date for photos, otherwise mtime.
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub reasons: Vec<HitReasonDto>,
    /// The thumbnail inline as a `data:image/jpeg;base64,…` URL, decrypted from the sealed cache
    /// (FEL-226); never a file path or a remote URL. The field name predates the encryption.
    #[serde(default)]
    pub thumbnail_path: Option<String>,
}

/// A time or type hint the query parser understood (soft prior), shown as a removable chip.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryPriorDto {
    /// Stable id the UI sends back in `disabled_priors` (e.g. `kind:photo`, `season:summer:2026`).
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderDto {
    pub path: String,
    pub file_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonStatus {
    pub version: String,
    pub pid: u32,
    pub ipc_endpoint: String,
    pub hf_hub_offline: bool,
    pub artifacts_verified: usize,
    pub artifacts_total: usize,
    pub memory_footprint_bytes: Option<u64>,
    pub keystore_backend: String,
    pub fs_watcher_backend: String,
    pub ocr_backend: String,
    pub provenance_backend: String,
    pub store: StoreStats,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcResponse {
    Pong,
    Status { status: Box<DaemonStatus> },
    SearchResults {
        request_id: u64,
        stage: SearchStage,
        hits: Vec<SearchHitDto>,
        latency_ms: f64,
        priors: Vec<QueryPriorDto>,
    },
    Folders {
        folders: Vec<FolderDto>,
    },
    ShuttingDown,
    Error { message: String },
}

async fn write_frame<W: AsyncWrite + Unpin, T: Serialize>(stream: &mut W, msg: &T) -> Result<()> {
    let payload = serde_json::to_vec(msg)?;
    if payload.len() > MAX_FRAME_BYTES {
        bail!("IPC frame exceeds {} bytes", MAX_FRAME_BYTES);
    }
    let len = payload.len() as u32;
    stream.write_all(&len.to_be_bytes()).await?;
    stream.write_all(&payload).await?;
    stream.flush().await?;
    Ok(())
}

async fn read_frame<R: AsyncRead + Unpin, T: for<'de> Deserialize<'de>>(stream: &mut R) -> Result<T> {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        bail!("Invalid IPC frame size: {len} bytes");
    }
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload).await?;
    let parsed = serde_json::from_slice(&payload)?;
    Ok(parsed)
}

/// Sends a single RPC request over the local Unix Domain Socket / Windows Named Pipe.
pub async fn send_request(endpoint: &str, request: &IpcRequest) -> Result<IpcResponse> {
    #[cfg(unix)]
    {
        let mut stream = tokio::net::UnixStream::connect(endpoint)
            .await
            .with_context(|| format!("Failed to connect to Unix Domain Socket {endpoint}"))?;
        write_frame(&mut stream, request).await?;
        let resp: IpcResponse = read_frame(&mut stream).await?;
        return Ok(resp);
    }

    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use tokio::net::windows::named_pipe::ClientOptions;
        const ERROR_PIPE_BUSY: i32 = 231;
        // Busy = the server has not opened its next pipe instance yet; the UI's `fast` and
        // `refined` requests arrive almost together.
        let mut retries = 50;
        let mut client = loop {
            match ClientOptions::new().open(endpoint) {
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && retries > 0 => {
                    retries -= 1;
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                opened => break opened.with_context(|| format!("Failed to connect to Named Pipe {endpoint}"))?,
            }
        };
        if !indexer_os::pipe_server_is_current_user(client.as_raw_handle())? {
            bail!("Named Pipe {endpoint} is served by another user's process; refusing to send");
        }
        write_frame(&mut client, request).await?;
        let resp: IpcResponse = read_frame(&mut client).await?;
        return Ok(resp);
    }
}

/// Runs the local IPC server until `Shutdown` is received or `shutdown_rx` triggers.
pub async fn serve_local_ipc<H, Fut>(
    endpoint: &str,
    shutdown_tx: watch::Sender<bool>,
    mut shutdown_rx: watch::Receiver<bool>,
    handler: H,
) -> Result<()>
where
    H: Fn(IpcRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = IpcResponse> + Send + 'static,
{
    let handler = Arc::new(handler);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        use std::path::Path;

        let sock_path = Path::new(endpoint);
        if let Some(parent) = sock_path.parent() {
            indexer_os::secure_private_dir(parent)?;
        }
        if sock_path.exists() {
            if tokio::net::UnixStream::connect(sock_path).await.is_ok() {
                bail!("Another indexer-pur daemon is already listening on {endpoint}");
            }
            std::fs::remove_file(sock_path)
                .with_context(|| format!("Failed to remove stale socket {endpoint}"))?;
        }

        let listener = tokio::net::UnixListener::bind(sock_path)
            .with_context(|| format!("Failed to bind Unix Domain Socket {endpoint}"))?;
        std::fs::set_permissions(sock_path, std::fs::Permissions::from_mode(0o600))
            .with_context(|| format!("Failed to set 0600 permissions on {endpoint}"))?;

        loop {
            tokio::select! {
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        break;
                    }
                }
                accepted = listener.accept() => {
                    let (mut stream, _) = accepted?;
                    let h = Arc::clone(&handler);
                    let tx = shutdown_tx.clone();
                    tokio::spawn(async move {
                        if let Ok(req) = read_frame::<_, IpcRequest>(&mut stream).await {
                            let is_shutdown = matches!(req, IpcRequest::Shutdown);
                            let resp = if is_shutdown {
                                IpcResponse::ShuttingDown
                            } else {
                                h(req).await
                            };
                            let _ = write_frame(&mut stream, &resp).await;
                            if is_shutdown {
                                let _ = tx.send(true);
                            }
                        }
                    });
                }
            }
        }

        let _ = std::fs::remove_file(sock_path);
        return Ok(());
    }

    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ServerOptions;

        let create = |first: bool| -> Result<_> {
            indexer_os::with_current_user_only_security_attributes(|attrs| {
                // SAFETY: `attrs` is a valid SECURITY_ATTRIBUTES* for the duration of this call.
                unsafe {
                    ServerOptions::new()
                        .first_pipe_instance(first)
                        .reject_remote_clients(true)
                        .create_with_security_attributes_raw(endpoint, attrs)
                }
            })?
            .with_context(|| format!("Failed to create Named Pipe {endpoint}"))
        };
        let mut server = create(true)?;

        loop {
            tokio::select! {
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        break;
                    }
                }
                res = server.connect() => {
                    res?;
                    let mut connected = server;
                    server = create(false)?;
                    let h = Arc::clone(&handler);
                    let tx = shutdown_tx.clone();
                    tokio::spawn(async move {
                        if let Ok(req) = read_frame::<_, IpcRequest>(&mut connected).await {
                            let is_shutdown = matches!(req, IpcRequest::Shutdown);
                            let resp = if is_shutdown {
                                IpcResponse::ShuttingDown
                            } else {
                                h(req).await
                            };
                            let _ = write_frame(&mut connected, &resp).await;
                            if is_shutdown {
                                let _ = tx.send(true);
                            }
                        }
                    });
                }
            }
        }
        return Ok(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The UI mock and the daemon both build against `ui/fixtures/ipc-v2.json`; a field added, renamed
    /// or dropped on either side breaks this round-trip.
    #[test]
    fn fixture_matches_contract() {
        #[derive(Serialize, Deserialize)]
        struct Fixture {
            requests: Vec<IpcRequest>,
            responses: Vec<IpcResponse>,
        }
        let raw: serde_json::Value =
            serde_json::from_str(include_str!("../../../ui/fixtures/ipc-v2.json")).unwrap();
        let typed: Fixture = serde_json::from_value(raw.clone()).unwrap();
        let back = serde_json::to_value(&typed).unwrap();
        assert_eq!(normalize_floats(back), normalize_floats(raw));
    }

    // f32 scores widen to f64 on re-serialization (7.42 → 7.420000076…); compare at f32 precision.
    fn normalize_floats(v: serde_json::Value) -> serde_json::Value {
        use serde_json::Value;
        match v {
            Value::Number(n) if n.is_f64() => serde_json::json!(n.as_f64().unwrap() as f32),
            Value::Array(a) => Value::Array(a.into_iter().map(normalize_floats).collect()),
            Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, normalize_floats(v))).collect()),
            other => other,
        }
    }

    #[tokio::test]
    async fn unix_or_pipe_ipc_roundtrip_and_0600_permissions() {
        #[cfg(unix)]
        let endpoint = {
            let dir = tempfile::Builder::new()
                .prefix("idxipc")
                .tempdir_in("/tmp")
                .unwrap();
            let path = dir.keep().join("t.sock");
            path.to_string_lossy().into_owned()
        };
        #[cfg(windows)]
        let endpoint = format!(r"\\.\pipe\indexer-pur-test-{}", std::process::id());

        let (tx, rx) = watch::channel(false);
        let ep_server = endpoint.clone();
        let server_task = tokio::spawn(async move {
            serve_local_ipc(&ep_server, tx, rx, |req| async move {
                match req {
                    IpcRequest::Ping => IpcResponse::Pong,
                    _ => IpcResponse::Error {
                        message: "unexpected".into(),
                    },
                }
            })
            .await
        });

        // Wait briefly for bind
        for _ in 0..40 {
            if send_request(&endpoint, &IpcRequest::Ping).await.is_ok() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&endpoint).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "Unix Domain Socket must have strict 0600 permissions");
        }

        let pong = send_request(&endpoint, &IpcRequest::Ping).await.unwrap();
        assert!(matches!(pong, IpcResponse::Pong));

        // The UI sends `fast` and `refined` together; on Windows a second client can hit a busy pipe.
        let ping = || send_request(&endpoint, &IpcRequest::Ping);
        let (a, b, c, d) = tokio::join!(ping(), ping(), ping(), ping());
        for r in [a, b, c, d] {
            assert!(matches!(r.unwrap(), IpcResponse::Pong));
        }

        let bye = send_request(&endpoint, &IpcRequest::Shutdown).await.unwrap();
        assert!(matches!(bye, IpcResponse::ShuttingDown));

        server_task.await.unwrap().unwrap();

        #[cfg(unix)]
        if let Some(parent) = std::path::Path::new(&endpoint).parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }
}
