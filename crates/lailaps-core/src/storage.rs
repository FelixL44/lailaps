use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use lailaps_os::{secure_private_dir, DbMasterKey};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

const SCHEMA_VERSION_V1: i64 = 1;

const SCHEMA_SQL_V1: &str = r#"
CREATE TABLE IF NOT EXISTS schema_migrations (
    version     INTEGER PRIMARY KEY,
    applied_at  INTEGER NOT NULL
);

-- Content-addressed blobs keyed by BLAKE3(file_bytes).
-- Split-Context invariance (PLAN.md §3.3): moving/renaming a file updates `files` in <5ms
-- without invalidating chunks, identity headers, OCR, or embeddings!
CREATE TABLE IF NOT EXISTS content_blobs (
    content_blake3       TEXT PRIMARY KEY,
    byte_size            INTEGER NOT NULL,
    mime_type            TEXT,
    language             TEXT,
    event_date           TEXT,
    identity_header      TEXT,
    ocr_word_count       INTEGER,
    has_text_embedding   INTEGER NOT NULL DEFAULT 0,
    has_photo_embedding  INTEGER NOT NULL DEFAULT 0,
    updated_at           INTEGER NOT NULL
);

-- Extrinsic filesystem & OS-provenance metadata per path.
CREATE TABLE IF NOT EXISTS files (
    file_id              INTEGER PRIMARY KEY AUTOINCREMENT,
    abs_path             TEXT NOT NULL UNIQUE,
    filename             TEXT NOT NULL,
    folder_path          TEXT NOT NULL,
    extension            TEXT,
    content_blake3       TEXT REFERENCES content_blobs(content_blake3) ON DELETE SET NULL,
    byte_size            INTEGER NOT NULL,
    mtime_unix_ns        INTEGER NOT NULL,
    is_cloud_stub        INTEGER NOT NULL DEFAULT 0,
    origin_domain        TEXT,
    where_from_json      TEXT,
    exif_datetime        TEXT,
    exif_lat             REAL,
    exif_lon             REAL,
    geo_resolved         TEXT,
    pass1_indexed_at     INTEGER,
    pass2_indexed_at     INTEGER
);

CREATE INDEX IF NOT EXISTS idx_files_content_blake3 ON files(content_blake3);
CREATE INDEX IF NOT EXISTS idx_files_folder_path ON files(folder_path);

-- Split-Context text/OCR chunks mapped to USearch vector keys.
CREATE TABLE IF NOT EXISTS chunks (
    chunk_id             INTEGER PRIMARY KEY AUTOINCREMENT,
    content_blake3       TEXT NOT NULL REFERENCES content_blobs(content_blake3) ON DELETE CASCADE,
    chunk_index          INTEGER NOT NULL,
    page_number          INTEGER,
    token_count          INTEGER NOT NULL,
    text_body            TEXT NOT NULL,
    vector_key           INTEGER UNIQUE,
    UNIQUE(content_blake3, chunk_index)
);

-- Interruptible, resumable 2-pass background indexing queue (PLAN.md §5).
CREATE TABLE IF NOT EXISTS index_queue (
    job_id               INTEGER PRIMARY KEY AUTOINCREMENT,
    abs_path             TEXT NOT NULL,
    pass                 INTEGER NOT NULL CHECK (pass IN (1, 2)),
    stage                TEXT NOT NULL,
    status               TEXT NOT NULL CHECK (status IN (
                             'pending', 'processing', 'done',
                             'skipped_secret', 'skipped_cloud_stub', 'failed'
                         )),
    priority             INTEGER NOT NULL DEFAULT 0,
    attempts             INTEGER NOT NULL DEFAULT 0,
    last_error           TEXT,
    updated_at           INTEGER NOT NULL,
    UNIQUE(abs_path, stage)
);

CREATE INDEX IF NOT EXISTS idx_queue_status_prio ON index_queue(status, pass, priority DESC);

-- Persistent OS filesystem watcher cursors (FSEvents EventId / Windows USN).
CREATE TABLE IF NOT EXISTS watcher_checkpoints (
    root_path            TEXT PRIMARY KEY,
    backend              TEXT NOT NULL,
    cursor               TEXT NOT NULL,
    updated_at           INTEGER NOT NULL
);
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueuePass {
    Pass1Metadata = 1,
    Pass2Deep = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueueStage {
    Metadata,
    FastText,
    PhotoSiglip2,
    Ocr,
    TextEmbed,
}

impl QueueStage {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Metadata => "metadata",
            Self::FastText => "fast_text",
            Self::PhotoSiglip2 => "photo_siglip2",
            Self::Ocr => "ocr",
            Self::TextEmbed => "text_embed",
        }
    }

    pub fn from_str(raw: &str) -> Option<Self> {
        match raw {
            "metadata" => Some(Self::Metadata),
            "fast_text" => Some(Self::FastText),
            "photo_siglip2" => Some(Self::PhotoSiglip2),
            "ocr" => Some(Self::Ocr),
            "text_embed" => Some(Self::TextEmbed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueueStatus {
    Pending,
    Processing,
    Done,
    SkippedSecret,
    SkippedCloudStub,
    Failed,
}

impl QueueStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Processing => "processing",
            Self::Done => "done",
            Self::SkippedSecret => "skipped_secret",
            Self::SkippedCloudStub => "skipped_cloud_stub",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueueJobRecord {
    pub job_id: i64,
    pub abs_path: String,
    pub pass: QueuePass,
    pub stage: QueueStage,
    pub priority: i32,
    pub attempts: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QueueBreakdown {
    pub pending: u64,
    pub processing: u64,
    pub done: u64,
    pub skipped_secret: u64,
    pub skipped_cloud_stub: u64,
    pub failed: u64,
}

#[derive(Debug, Clone)]
pub struct ContentBlobInput<'a> {
    pub content_blake3: &'a str,
    pub byte_size: u64,
    pub mime_type: Option<&'a str>,
    pub language: Option<&'a str>,
    pub event_date: Option<&'a str>,
    pub identity_header: Option<&'a str>,
    pub ocr_word_count: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct FileRecordInput<'a> {
    pub abs_path: &'a str,
    pub filename: &'a str,
    pub folder_path: &'a str,
    pub extension: Option<&'a str>,
    pub content_blake3: Option<&'a str>,
    pub byte_size: u64,
    pub mtime_unix_ns: i64,
    pub is_cloud_stub: bool,
    pub origin_domain: Option<&'a str>,
    pub where_from_json: Option<&'a str>,
    pub exif_datetime: Option<&'a str>,
    pub exif_lat: Option<f64>,
    pub exif_lon: Option<f64>,
    pub geo_resolved: Option<&'a str>,
}

#[derive(Debug, Clone)]
pub struct ChunkInput<'a> {
    pub content_blake3: &'a str,
    pub chunk_index: u32,
    pub page_number: Option<u32>,
    pub token_count: u32,
    pub text_body: &'a str,
    pub vector_key: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreStats {
    pub sqlcipher_version: String,
    pub sqlite_version: String,
    pub schema_version: i64,
    pub total_files: u64,
    pub cloud_stubs: u64,
    pub content_blobs: u64,
    pub total_chunks: u64,
    pub pending_queue_jobs: u64,
}

pub struct EncryptedStore {
    conn: Connection,
    cipher_version: String,
}

impl EncryptedStore {
    /// Opens or creates an AES-256 `SQLCipher` database inside a `0700` private directory.
    /// Fails closed if `SQLCipher` encryption is not active or if the key is wrong.
    pub fn open(db_path: &Path, master_key: &DbMasterKey) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            secure_private_dir(parent)?;
        }

        let conn = Connection::open(db_path)
            .with_context(|| format!("Failed to open SQLCipher database {}", db_path.display()))?;

        // 1. Apply 256-bit raw hex key before ANY database page read/write.
        let raw_hex = master_key.to_sqlcipher_raw_hex_literal();
        conn.pragma_update(None, "key", raw_hex.as_str())
            .context("Failed to apply SQLCipher PRAGMA key")?;

        // 2. Verify SQLCipher engine is genuinely active (never allow silent unencrypted SQLite).
        let cipher_version: Option<String> = conn
            .query_row("PRAGMA cipher_version;", [], |row| row.get(0))
            .optional()
            .context("Failed to query PRAGMA cipher_version")?;
        let Some(cipher_version) = cipher_version.filter(|s| !s.trim().is_empty()) else {
            bail!("SQLCipher is NOT active on rusqlite connection (PRAGMA cipher_version returned empty)");
        };

        // 3. Enable SQLCipher memory scrubbing and force page-1 authentication check immediately.
        let _ = conn.execute_batch(
            "PRAGMA cipher_memory_security = ON;
             PRAGMA foreign_keys = ON;
             PRAGMA temp_store = MEMORY;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;",
        );
        let _: i64 = conn
            .query_row("SELECT count(*) FROM sqlite_master;", [], |r| r.get(0))
            .context("SQLCipher key verification failed (wrong key or corrupted database)")?;

        #[cfg(unix)]
        if db_path.exists() {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(db_path, std::fs::Permissions::from_mode(0o600));
        }

        let store = Self {
            conn,
            cipher_version,
        };
        store.apply_migrations()?;
        Ok(store)
    }

    pub fn cipher_version(&self) -> &str {
        &self.cipher_version
    }

    fn apply_migrations(&self) -> Result<()> {
        self.conn
            .execute_batch(SCHEMA_SQL_V1)
            .context("Failed to apply SQLCipher schema v1")?;
        let now = unix_now_secs();
        self.conn.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            params![SCHEMA_VERSION_V1, now],
        )?;
        Ok(())
    }

    pub fn upsert_content_blob(&self, input: &ContentBlobInput<'_>) -> Result<()> {
        let now = unix_now_secs();
        self.conn.execute(
            "INSERT INTO content_blobs (
                content_blake3, byte_size, mime_type, language, event_date,
                identity_header, ocr_word_count, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(content_blake3) DO UPDATE SET
                mime_type = COALESCE(excluded.mime_type, content_blobs.mime_type),
                language = COALESCE(excluded.language, content_blobs.language),
                event_date = COALESCE(excluded.event_date, content_blobs.event_date),
                identity_header = COALESCE(excluded.identity_header, content_blobs.identity_header),
                ocr_word_count = COALESCE(excluded.ocr_word_count, content_blobs.ocr_word_count),
                updated_at = excluded.updated_at",
            params![
                input.content_blake3,
                input.byte_size as i64,
                input.mime_type,
                input.language,
                input.event_date,
                input.identity_header,
                input.ocr_word_count.map(i64::from),
                now,
            ],
        )?;
        Ok(())
    }

    pub fn upsert_file_record(&self, input: &FileRecordInput<'_>) -> Result<i64> {
        let now = unix_now_secs();
        self.conn.execute(
            "INSERT INTO files (
                abs_path, filename, folder_path, extension, content_blake3,
                byte_size, mtime_unix_ns, is_cloud_stub, origin_domain,
                where_from_json, exif_datetime, exif_lat, exif_lon, geo_resolved,
                pass1_indexed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
             ON CONFLICT(abs_path) DO UPDATE SET
                filename = excluded.filename,
                folder_path = excluded.folder_path,
                extension = excluded.extension,
                content_blake3 = excluded.content_blake3,
                byte_size = excluded.byte_size,
                mtime_unix_ns = excluded.mtime_unix_ns,
                is_cloud_stub = excluded.is_cloud_stub,
                origin_domain = excluded.origin_domain,
                where_from_json = excluded.where_from_json,
                exif_datetime = excluded.exif_datetime,
                exif_lat = excluded.exif_lat,
                exif_lon = excluded.exif_lon,
                geo_resolved = excluded.geo_resolved,
                pass1_indexed_at = excluded.pass1_indexed_at",
            params![
                input.abs_path,
                input.filename,
                input.folder_path,
                input.extension,
                input.content_blake3,
                input.byte_size as i64,
                input.mtime_unix_ns,
                i64::from(input.is_cloud_stub),
                input.origin_domain,
                input.where_from_json,
                input.exif_datetime,
                input.exif_lat,
                input.exif_lon,
                input.geo_resolved,
                now,
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT file_id FROM files WHERE abs_path = ?1",
            params![input.abs_path],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn upsert_chunk(&self, input: &ChunkInput<'_>) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO chunks (
                content_blake3, chunk_index, page_number, token_count, text_body, vector_key
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(content_blake3, chunk_index) DO UPDATE SET
                page_number = excluded.page_number,
                token_count = excluded.token_count,
                text_body = excluded.text_body,
                vector_key = excluded.vector_key",
            params![
                input.content_blake3,
                i64::from(input.chunk_index),
                input.page_number.map(i64::from),
                i64::from(input.token_count),
                input.text_body,
                input.vector_key,
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT chunk_id FROM chunks WHERE content_blake3 = ?1 AND chunk_index = ?2",
            params![input.content_blake3, i64::from(input.chunk_index)],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn enqueue_job(
        &self,
        abs_path: &str,
        pass: QueuePass,
        stage: QueueStage,
        priority: i32,
    ) -> Result<()> {
        let now = unix_now_secs();
        self.conn.execute(
            "INSERT INTO index_queue (abs_path, pass, stage, status, priority, updated_at)
             VALUES (?1, ?2, ?3, 'pending', ?4, ?5)
             ON CONFLICT(abs_path, stage) DO UPDATE SET
                status = 'pending',
                priority = excluded.priority,
                updated_at = excluded.updated_at",
            params![abs_path, pass as i64, stage.as_str(), priority, now],
        )?;
        Ok(())
    }

    pub fn record_queue_status(
        &self,
        abs_path: &str,
        pass: QueuePass,
        stage: QueueStage,
        status: QueueStatus,
        note: Option<&str>,
    ) -> Result<()> {
        let now = unix_now_secs();
        self.conn.execute(
            "INSERT INTO index_queue (abs_path, pass, stage, status, priority, last_error, updated_at)
             VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6)
             ON CONFLICT(abs_path, stage) DO UPDATE SET
                status = excluded.status,
                last_error = excluded.last_error,
                updated_at = excluded.updated_at",
            params![abs_path, pass as i64, stage.as_str(), status.as_str(), note, now],
        )?;
        Ok(())
    }

    /// Executes `f` inside an atomic SQLite `IMMEDIATE` transaction for fast batched ingestion.
    pub fn with_transaction<T, F>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Self) -> Result<T>,
    {
        self.conn.execute_batch("BEGIN IMMEDIATE;")?;
        match f(self) {
            Ok(val) => {
                self.conn.execute_batch("COMMIT;")?;
                Ok(val)
            }
            Err(err) => {
                let _ = self.conn.execute_batch("ROLLBACK;");
                Err(err)
            }
        }
    }

    /// Resets any jobs stranded in `'processing'` from a previous interrupted run back to `'pending'`.
    pub fn reset_interrupted_jobs(&self) -> Result<usize> {
        let now = unix_now_secs();
        let count = self.conn.execute(
            "UPDATE index_queue SET status = 'pending', updated_at = ?1 WHERE status = 'processing'",
            params![now],
        )?;
        Ok(count)
    }

    /// Atomically claims up to `limit` pending jobs (optionally filtered by `stage`), marking them `'processing'`.
    pub fn claim_next_jobs(
        &self,
        stage_filter: Option<QueueStage>,
        limit: usize,
    ) -> Result<Vec<QueueJobRecord>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        self.with_transaction(|store| {
            let mut jobs = Vec::new();
            if let Some(st) = stage_filter {
                let mut stmt = store.conn.prepare(
                    "SELECT job_id, abs_path, pass, stage, priority, attempts
                     FROM index_queue
                     WHERE status = 'pending' AND stage = ?1
                     ORDER BY pass ASC, priority DESC, job_id ASC
                     LIMIT ?2",
                )?;
                let rows = stmt.query_map(params![st.as_str(), limit as i64], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i32>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                })?;
                for row in rows {
                    let (job_id, abs_path, pass_num, stage_str, priority, attempts) = row?;
                    if let Some(parsed_stage) = QueueStage::from_str(&stage_str) {
                        jobs.push(QueueJobRecord {
                            job_id,
                            abs_path,
                            pass: if pass_num == 1 {
                                QueuePass::Pass1Metadata
                            } else {
                                QueuePass::Pass2Deep
                            },
                            stage: parsed_stage,
                            priority,
                            attempts: (attempts + 1) as u32,
                        });
                    }
                }
            } else {
                let mut stmt = store.conn.prepare(
                    "SELECT job_id, abs_path, pass, stage, priority, attempts
                     FROM index_queue
                     WHERE status = 'pending'
                     ORDER BY pass ASC, priority DESC, job_id ASC
                     LIMIT ?1",
                )?;
                let rows = stmt.query_map(params![limit as i64], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i32>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                })?;
                for row in rows {
                    let (job_id, abs_path, pass_num, stage_str, priority, attempts) = row?;
                    if let Some(parsed_stage) = QueueStage::from_str(&stage_str) {
                        jobs.push(QueueJobRecord {
                            job_id,
                            abs_path,
                            pass: if pass_num == 1 {
                                QueuePass::Pass1Metadata
                            } else {
                                QueuePass::Pass2Deep
                            },
                            stage: parsed_stage,
                            priority,
                            attempts: (attempts + 1) as u32,
                        });
                    }
                }
            }

            let now = unix_now_secs();
            for j in &jobs {
                store.conn.execute(
                    "UPDATE index_queue
                     SET status = 'processing', attempts = attempts + 1, updated_at = ?1
                     WHERE job_id = ?2",
                    params![now, j.job_id],
                )?;
            }
            Ok(jobs)
        })
    }

    pub fn complete_job(
        &self,
        job_id: i64,
        status: QueueStatus,
        last_error: Option<&str>,
    ) -> Result<()> {
        let now = unix_now_secs();
        self.conn.execute(
            "UPDATE index_queue SET status = ?1, last_error = ?2, updated_at = ?3 WHERE job_id = ?4",
            params![status.as_str(), last_error, now, job_id],
        )?;
        Ok(())
    }

    /// Purges every trace of `abs_path` from `files` and `index_queue` (and orphaned `content_blobs`)
    /// if Layer-2 content inspection discovers a secret inside a normal-named file!
    pub fn purge_secret_path(&self, abs_path: &str) -> Result<()> {
        self.with_transaction(|store| {
            let maybe_b3: Option<String> = store
                .conn
                .query_row(
                    "SELECT content_blake3 FROM files WHERE abs_path = ?1",
                    params![abs_path],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();

            store
                .conn
                .execute("DELETE FROM files WHERE abs_path = ?1", params![abs_path])?;
            store.conn.execute(
                "DELETE FROM index_queue WHERE abs_path = ?1",
                params![abs_path],
            )?;

            if let Some(b3) = maybe_b3 {
                let remaining_refs: i64 = store.conn.query_row(
                    "SELECT COUNT(*) FROM files WHERE content_blake3 = ?1",
                    params![b3],
                    |r| r.get(0),
                )?;
                if remaining_refs == 0 {
                    store.conn.execute(
                        "DELETE FROM content_blobs WHERE content_blake3 = ?1",
                        params![b3],
                    )?;
                }
            }
            Ok(())
        })
    }

    /// Returns `true` if `content_blake3` already has parsed text chunks stored in `SQLCipher`
    /// (enabling `< 1 ms` move/rename/copy invariance without re-parsing!).
    pub fn has_chunks_for_blake3(&self, content_blake3: &str) -> Result<bool> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM chunks WHERE content_blake3 = ?1",
            params![content_blake3],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn mark_file_pass2_done(&self, abs_path: &str) -> Result<()> {
        let now = unix_now_secs();
        self.conn.execute(
            "UPDATE files SET pass2_indexed_at = ?1 WHERE abs_path = ?2",
            params![now, abs_path],
        )?;
        Ok(())
    }

    pub fn queue_breakdown(&self) -> Result<QueueBreakdown> {
        let mut out = QueueBreakdown::default();
        let mut stmt = self
            .conn
            .prepare("SELECT status, COUNT(*) FROM index_queue GROUP BY status")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (status, cnt) = row?;
            let c = cnt as u64;
            match status.as_str() {
                "pending" => out.pending = c,
                "processing" => out.processing = c,
                "done" => out.done = c,
                "skipped_secret" => out.skipped_secret = c,
                "skipped_cloud_stub" => out.skipped_cloud_stub = c,
                "failed" => out.failed = c,
                _ => {}
            }
        }
        Ok(out)
    }

    pub fn save_watcher_checkpoint(
        &self,
        root_path: &str,
        backend: &str,
        cursor: &str,
    ) -> Result<()> {
        let now = unix_now_secs();
        self.conn.execute(
            "INSERT INTO watcher_checkpoints (root_path, backend, cursor, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(root_path) DO UPDATE SET
                backend = excluded.backend,
                cursor = excluded.cursor,
                updated_at = excluded.updated_at",
            params![root_path, backend, cursor, now],
        )?;
        Ok(())
    }

    pub fn load_watcher_checkpoint(&self, root_path: &str) -> Result<Option<(String, String)>> {
        self.conn
            .query_row(
                "SELECT backend, cursor FROM watcher_checkpoints WHERE root_path = ?1",
                params![root_path],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn checkpoint_wal(&self) -> Result<()> {
        self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    pub fn stats(&self) -> Result<StoreStats> {
        let sqlite_version: String =
            self.conn
                .query_row("SELECT sqlite_version();", [], |r| r.get(0))?;
        let schema_version: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations;",
            [],
            |r| r.get(0),
        )?;
        let total_files: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM files;", [], |r| r.get(0))?;
        let cloud_stubs: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM files WHERE is_cloud_stub = 1;",
            [],
            |r| r.get(0),
        )?;
        let content_blobs: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM content_blobs;", [], |r| r.get(0))?;
        let total_chunks: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM chunks;", [], |r| r.get(0))?;
        let pending_queue_jobs: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM index_queue WHERE status = 'pending';",
            [],
            |r| r.get(0),
        )?;

        Ok(StoreStats {
            sqlcipher_version: self.cipher_version.clone(),
            sqlite_version,
            schema_version,
            total_files: total_files as u64,
            cloud_stubs: cloud_stubs as u64,
            content_blobs: content_blobs as u64,
            total_chunks: total_chunks as u64,
            pending_queue_jobs: pending_queue_jobs as u64,
        })
    }
}

/// Computes `BLAKE3` hex digest of in-memory bytes.
pub fn compute_blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// Streams a file and returns `(blake3_hex, byte_size)`.
pub fn compute_file_blake3_hex(path: &Path) -> Result<(String, u64)> {
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok((hasher.finalize().to_hex().to_string(), total))
}

/// Cryptographic audit helper: verifies that `db_path` (and any `-wal` sidecar) has NO plaintext
/// SQLite header (`"SQLite format 3\0"`), contains none of `forbidden_plaintext_probes`, and
/// rejects opening with a wrong 256-bit key.
pub fn verify_ciphertext_on_disk(
    db_path: &Path,
    forbidden_plaintext_probes: &[&[u8]],
) -> Result<()> {
    let raw = std::fs::read(db_path)
        .with_context(|| format!("Failed to read raw DB file {}", db_path.display()))?;
    if raw.is_empty() {
        bail!("Encrypted database file {} is empty", db_path.display());
    }
    if raw.starts_with(b"SQLite format 3") {
        bail!(
            "SECURITY FAILURE: {} starts with unencrypted SQLite header!",
            db_path.display()
        );
    }

    let mut files_to_scan = vec![raw];
    let wal_path = db_path.with_file_name(format!(
        "{}-wal",
        db_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
    ));
    if wal_path.exists() {
        files_to_scan.push(std::fs::read(&wal_path)?);
    }

    for bytes in &files_to_scan {
        for probe in forbidden_plaintext_probes {
            if !probe.is_empty() && bytes.windows(probe.len()).any(|w| w == *probe) {
                bail!(
                    "SECURITY FAILURE: plaintext probe leaked into raw SQLCipher bytes on disk!"
                );
            }
        }
    }

    // Also prove opening with a random wrong key fails closed.
    let wrong_key = DbMasterKey::generate_random()?;
    if EncryptedStore::open(db_path, &wrong_key).is_ok() {
        bail!("SECURITY FAILURE: EncryptedStore accepted a random wrong 256-bit key!");
    }

    Ok(())
}

fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlcipher_encrypts_at_rest_and_rejects_wrong_key() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("priv").join("index.sqlcipher.db");
        let key = DbMasterKey::generate_random().unwrap();

        let secret_path = "/Users/Secret/Documents/Studienbescheinigung_Guadalajara_2024.pdf";
        let secret_chunk = "Certificado oficial de estudios — Universidad de Guadalajara, Jalisco";
        let b3 = compute_blake3_hex(secret_chunk.as_bytes());

        {
            let store = EncryptedStore::open(&db_path, &key).unwrap();
            assert!(!store.cipher_version().is_empty());

            store
                .upsert_content_blob(&ContentBlobInput {
                    content_blake3: &b3,
                    byte_size: secret_chunk.len() as u64,
                    mime_type: Some("application/pdf"),
                    language: Some("es"),
                    event_date: Some("2024-08-15"),
                    identity_header: Some("[es | 2024-08-15 | Certificado de Estudios UDG]"),
                    ocr_word_count: Some(42),
                })
                .unwrap();

            store
                .upsert_file_record(&FileRecordInput {
                    abs_path: secret_path,
                    filename: "scan_0034.pdf",
                    folder_path: "/Users/Secret/Documents",
                    extension: Some("pdf"),
                    content_blake3: Some(&b3),
                    byte_size: 128_000,
                    mtime_unix_ns: 1_700_000_000,
                    is_cloud_stub: false,
                    origin_domain: Some("siiiau.udg.mx"),
                    where_from_json: Some("[\"https://siiiau.udg.mx/cert.pdf\"]"),
                    exif_datetime: None,
                    exif_lat: Some(20.67738),
                    exif_lon: Some(-103.34749),
                    geo_resolved: Some("Guadalajara, Jalisco, Mexiko"),
                })
                .unwrap();

            store
                .upsert_chunk(&ChunkInput {
                    content_blake3: &b3,
                    chunk_index: 0,
                    page_number: Some(1),
                    token_count: 14,
                    text_body: secret_chunk,
                    vector_key: Some(1001),
                })
                .unwrap();

            store
                .enqueue_job(secret_path, QueuePass::Pass2Deep, QueueStage::TextEmbed, 10)
                .unwrap();
            store
                .save_watcher_checkpoint("/Users/Secret/Documents", "macos-fsevents", "981723")
                .unwrap();
            store.checkpoint_wal().unwrap();

            let stats = store.stats().unwrap();
            assert_eq!(stats.total_files, 1);
            assert_eq!(stats.content_blobs, 1);
            assert_eq!(stats.total_chunks, 1);
            assert_eq!(stats.pending_queue_jobs, 1);
        }

        // Verify raw file on disk is true ciphertext and rejects wrong keys.
        verify_ciphertext_on_disk(
            &db_path,
            &[
                secret_path.as_bytes(),
                secret_chunk.as_bytes(),
                b"siiiau.udg.mx",
                b"Guadalajara",
            ],
        )
        .unwrap();

        // Re-open with original key succeeds and preserves all records.
        let reopened = EncryptedStore::open(&db_path, &key).unwrap();
        assert_eq!(reopened.stats().unwrap().total_chunks, 1);
        assert_eq!(
            reopened
                .load_watcher_checkpoint("/Users/Secret/Documents")
                .unwrap(),
            Some(("macos-fsevents".to_string(), "981723".to_string()))
        );
    }
}
