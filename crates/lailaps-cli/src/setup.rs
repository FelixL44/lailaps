use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::Instant;

use anyhow::{bail, Context, Result};
use futures_util::StreamExt;
use lailaps_core::{
    artifacts::verify_single_artifact, unpack_bundled_gzip_artifact, verify_all_artifacts,
    ArtifactSource, ArtifactSpec, ArtifactStatus, RuntimePaths, CEILING_ARTIFACTS, PINNED_ARTIFACTS,
};
use sha2::{Digest, Sha256};

/// Explicit setup workflow (AGENTS.md Rule 2): the ONLY place in `lailaps` allowed to make
/// outbound HTTPS requests, strictly to immutable commit-pinned artifact URLs with SHA-256 checks.
pub async fn run_setup(paths: &RuntimePaths, verify_only: bool, ceiling: bool) -> Result<()> {
    println!(
        "==> lailaps setup (root: {}, verify_only: {})",
        paths.root_dir.display(),
        verify_only
    );

    if verify_only {
        let results = verify_all_artifacts(&paths.root_dir)?;
        let mut failed = 0usize;
        for r in &results {
            if r.status.is_verified() {
                println!(
                    "  [OK] {:28} {:8.2} MiB  sha256={}",
                    r.id,
                    r.expected_size_bytes as f64 / (1024.0 * 1024.0),
                    &r.expected_sha256[..16]
                );
            } else {
                failed += 1;
                println!("  [FAIL] {:26} {:?}", r.id, r.status);
            }
        }
        if failed > 0 {
            bail!("{failed}/{} pinned artifacts failed verification", results.len());
        }
        println!("==> All {} pinned artifacts verified offline.", results.len());
        return Ok(());
    }

    std::fs::create_dir_all(&paths.models_dir)?;
    std::fs::create_dir_all(&paths.data_dir)?;
    paths.ensure_private_index_dir()?;

    let client = reqwest::Client::builder()
        .user_agent("lailaps-setup/0.1")
        .connect_timeout(std::time::Duration::from_secs(20))
        .build()
        .context("Failed to initialize TLS HTTP client for setup")?;

    let started = Instant::now();
    let ceiling_specs: &[ArtifactSpec] = if ceiling { CEILING_ARTIFACTS } else { &[] };
    let total = PINNED_ARTIFACTS.len() + ceiling_specs.len();
    for (idx, spec) in PINNED_ARTIFACTS.iter().chain(ceiling_specs).enumerate() {
        let check = verify_single_artifact(&paths.root_dir, spec)?;
        if check.status == ArtifactStatus::Verified {
            println!(
                "  [{:>2}/{}] [CACHED] {:26} ({:.2} MiB, sha256={}…)",
                idx + 1,
                total,
                spec.id,
                spec.expected_size_bytes as f64 / (1024.0 * 1024.0),
                &spec.expected_sha256[..12]
            );
            continue;
        }

        match spec.source {
            ArtifactSource::BundledGzip { .. } => {
                println!(
                    "  [{:>2}/{}] [UNPACK] {:26} -> {}",
                    idx + 1,
                    total,
                    spec.id,
                    spec.target_rel_path
                );
                unpack_bundled_gzip_artifact(&paths.root_dir, spec)?;
            }
            ArtifactSource::RemoteHttps { url } => {
                download_and_verify_https(&client, &paths.root_dir, (idx + 1, total), spec, url).await?;
            }
        }
    }

    // Final offline verification pass across every requested artifact
    let mut final_checks = verify_all_artifacts(&paths.root_dir)?;
    for spec in ceiling_specs {
        final_checks.push(verify_single_artifact(&paths.root_dir, spec)?);
    }
    for r in &final_checks {
        if !r.status.is_verified() {
            bail!("Post-setup verification failed for {}: {:?}", r.id, r.status);
        }
    }

    let total_mib: f64 = PINNED_ARTIFACTS
        .iter()
        .chain(ceiling_specs)
        .map(|s| s.expected_size_bytes as f64)
        .sum::<f64>()
        / (1024.0 * 1024.0);
    println!(
        "==> Setup complete in {:.1}s: {}/{} artifacts SHA-256 verified ({:.1} MiB total).",
        started.elapsed().as_secs_f64(),
        final_checks.len(),
        total,
        total_mib
    );
    Ok(())
}

async fn download_and_verify_https(
    client: &reqwest::Client,
    root_dir: &Path,
    (ordinal, total): (usize, usize),
    spec: &ArtifactSpec,
    url: &str,
) -> Result<()> {
    let target_path = root_dir.join(spec.target_rel_path);
    if let Some(parent) = target_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let part_path = target_path.with_extension("download.part");

    let mib = spec.expected_size_bytes as f64 / (1024.0 * 1024.0);
    println!(
        "  [{:>2}/{}] [FETCH ] {:26} ({:.2} MiB)",
        ordinal,
        total,
        spec.id,
        mib
    );

    let t0 = Instant::now();
    let resp = client
        .get(url)
        .send()
        .await
        .with_context(|| format!("GET failed for {}", spec.id))?
        .error_for_status()
        .with_context(|| format!("HTTP status error downloading {}", spec.id))?;

    let file = File::create(&part_path)
        .with_context(|| format!("Failed to create {}", part_path.display()))?;
    let mut writer = BufWriter::with_capacity(1024 * 1024, file);
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut next_progress_pct: u64 = 5; // small steps: the app shows them as its progress bar

    let mut stream = resp.bytes_stream();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.with_context(|| format!("Stream error while fetching {}", spec.id))?;
        writer.write_all(&chunk)?;
        hasher.update(&chunk);
        downloaded += chunk.len() as u64;

        if spec.expected_size_bytes >= 20 * 1024 * 1024 {
            let pct = (downloaded * 100) / spec.expected_size_bytes;
            if pct >= next_progress_pct && next_progress_pct < 100 {
                let elapsed = t0.elapsed().as_secs_f64().max(0.001);
                let speed = (downloaded as f64 / (1024.0 * 1024.0)) / elapsed;
                println!(
                    "           ... {:>3}% ({:.1} / {:.1} MiB @ {:.1} MiB/s)",
                    pct,
                    downloaded as f64 / (1024.0 * 1024.0),
                    mib,
                    speed
                );
                next_progress_pct = pct + 5;
            }
        }
    }

    writer.flush()?;
    let inner = writer
        .into_inner()
        .map_err(|e| anyhow::anyhow!("Buffer flush error: {e}"))?;
    inner.sync_all()?;
    drop(inner);

    let actual_sha256 = hex::encode(hasher.finalize());
    if downloaded != spec.expected_size_bytes {
        let _ = std::fs::remove_file(&part_path);
        bail!(
            "Size mismatch for {}: downloaded {} bytes, expected {} bytes",
            spec.id,
            downloaded,
            spec.expected_size_bytes
        );
    }
    if actual_sha256 != spec.expected_sha256 {
        let _ = std::fs::remove_file(&part_path);
        bail!(
            "SHA-256 mismatch for {}: got {}, expected {}",
            spec.id,
            actual_sha256,
            spec.expected_sha256
        );
    }

    std::fs::rename(&part_path, &target_path)?;
    let secs = t0.elapsed().as_secs_f64().max(0.001);
    println!(
        "           [PIN OK] {:26} sha256={}… ({:.1}s)",
        spec.id,
        &actual_sha256[..16],
        secs
    );
    Ok(())
}
