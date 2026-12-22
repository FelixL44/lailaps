use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, Serialize)]
pub enum ArtifactSource {
    /// Immutable commit-pinned HTTPS artifact fetched exclusively during `indexer-pur setup`.
    RemoteHttps { url: &'static str },
    /// Deterministic gzipped asset bundled in the repository and unpacked during `setup`.
    BundledGzip {
        bundled_rel_path: &'static str,
        bundled_gz_size: u64,
        bundled_gz_sha256: &'static str,
    },
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ArtifactSpec {
    pub id: &'static str,
    pub group: &'static str,
    pub target_rel_path: &'static str,
    pub expected_size_bytes: u64,
    pub expected_sha256: &'static str,
    pub source: ArtifactSource,
}

/// Complete SHA-256-pinned runtime artifact manifest for `indexer-pur` (AGENTS.md Rule 2 & 5).
///
/// Every remote URL is pinned to an immutable git commit hash so builds remain 100% reproducible.
/// Warm memory layout:
/// - Photo search query tower: `siglip2-text-int8` (~270 MB)
/// - Photo indexing tower (Pass 2 only): `siglip2-vision-fp16` (~177 MB)
/// - Text embedding: `Qwen3-Embedding-0.6B-Q8_0.gguf` (~610 MB)
/// - Cross-encoder reranker: `qwen3-reranker-0.6b-q8_0.gguf` (~610 MB, mmap-backed)
/// - Offline EXIF reverse geocoder: `cities15000_enriched.tsv` (34,298 cities, ~3.45 MB)
pub const PINNED_ARTIFACTS: &[ArtifactSpec] = &[
    ArtifactSpec {
        id: "siglip2-config",
        group: "siglip2",
        target_rel_path: "models/siglip2/config.json",
        expected_size_bytes: 435,
        expected_sha256: "e43a9f7692d3819886a82cb2097048258d444f123c67d37ec825f9345b019cf2",
        source: ArtifactSource::RemoteHttps {
            url: "https://huggingface.co/onnx-community/siglip2-base-patch16-224-ONNX/resolve/dedd1e35000301332db9d8d769b3c0f9d5af72ad/config.json",
        },
    },
    ArtifactSpec {
        id: "siglip2-preprocessor-config",
        group: "siglip2",
        target_rel_path: "models/siglip2/preprocessor_config.json",
        expected_size_bytes: 394,
        expected_sha256: "9b36b57ebaf20f09bf4c22100ccc21877ea6bfe5aead0c00c59f8af8ccefacfc",
        source: ArtifactSource::RemoteHttps {
            url: "https://huggingface.co/onnx-community/siglip2-base-patch16-224-ONNX/resolve/dedd1e35000301332db9d8d769b3c0f9d5af72ad/preprocessor_config.json",
        },
    },
    ArtifactSpec {
        id: "siglip2-tokenizer-config",
        group: "siglip2",
        target_rel_path: "models/siglip2/tokenizer_config.json",
        expected_size_bytes: 47_240,
        expected_sha256: "7c3a247599e741bceba1a3fe0285aea88d1044dc1fad2caa1e48cdd9fd25f630",
        source: ArtifactSource::RemoteHttps {
            url: "https://huggingface.co/onnx-community/siglip2-base-patch16-224-ONNX/resolve/dedd1e35000301332db9d8d769b3c0f9d5af72ad/tokenizer_config.json",
        },
    },
    ArtifactSpec {
        id: "siglip2-special-tokens",
        group: "siglip2",
        target_rel_path: "models/siglip2/special_tokens_map.json",
        expected_size_bytes: 636,
        expected_sha256: "baec30ea10906f16adb8c18af7a34023002c1746542612b8b41c9f09e1351351",
        source: ArtifactSource::RemoteHttps {
            url: "https://huggingface.co/onnx-community/siglip2-base-patch16-224-ONNX/resolve/dedd1e35000301332db9d8d769b3c0f9d5af72ad/special_tokens_map.json",
        },
    },
    ArtifactSpec {
        id: "siglip2-tokenizer",
        group: "siglip2",
        target_rel_path: "models/siglip2/tokenizer.json",
        expected_size_bytes: 34_363_039,
        expected_sha256: "cb9140fae3ac5122c972d37adf83e1248471a38147ad76f8215c8872c6fd8322",
        source: ArtifactSource::RemoteHttps {
            url: "https://huggingface.co/onnx-community/siglip2-base-patch16-224-ONNX/resolve/dedd1e35000301332db9d8d769b3c0f9d5af72ad/tokenizer.json",
        },
    },
    ArtifactSpec {
        id: "siglip2-vision-fp16",
        group: "siglip2",
        target_rel_path: "models/siglip2/vision_model_fp16.onnx",
        expected_size_bytes: 186_039_516,
        expected_sha256: "a1959f7bd3993a607e48839f6d01e25b876fe76afda301b028b78eef68aabd95",
        source: ArtifactSource::RemoteHttps {
            url: "https://huggingface.co/onnx-community/siglip2-base-patch16-224-ONNX/resolve/dedd1e35000301332db9d8d769b3c0f9d5af72ad/onnx/vision_model_fp16.onnx",
        },
    },
    ArtifactSpec {
        id: "siglip2-text-int8",
        group: "siglip2",
        target_rel_path: "models/siglip2/text_model_int8.onnx",
        expected_size_bytes: 283_438_275,
        expected_sha256: "3a0603d3a00c05a80a6ded4743c16aaac7b1e62cdcc7e362e7ce418659b96400",
        source: ArtifactSource::RemoteHttps {
            url: "https://huggingface.co/onnx-community/siglip2-base-patch16-224-ONNX/resolve/dedd1e35000301332db9d8d769b3c0f9d5af72ad/onnx/text_model_int8.onnx",
        },
    },
    ArtifactSpec {
        id: "qwen3-embedding-0.6b-q8_0",
        group: "qwen3-embedding",
        target_rel_path: "models/qwen3-embedding/Qwen3-Embedding-0.6B-Q8_0.gguf",
        expected_size_bytes: 639_150_592,
        expected_sha256: "06507c7b42688469c4e7298b0a1e16deff06caf291cf0a5b278c308249c3e439",
        source: ArtifactSource::RemoteHttps {
            url: "https://huggingface.co/Qwen/Qwen3-Embedding-0.6B-GGUF/resolve/370f27d7550e0def9b39c1f16d3fbaa13aa67728/Qwen3-Embedding-0.6B-Q8_0.gguf",
        },
    },
    ArtifactSpec {
        id: "qwen3-reranker-0.6b-q8_0",
        group: "qwen3-reranker",
        target_rel_path: "models/qwen3-reranker/qwen3-reranker-0.6b-q8_0.gguf",
        expected_size_bytes: 639_153_184,
        expected_sha256: "22c9979ce4fbcdc5acdc310c6641c32797eff1aa980b8f7a2db8a8ea23429a48",
        source: ArtifactSource::RemoteHttps {
            url: "https://huggingface.co/ggml-org/Qwen3-Reranker-0.6B-Q8_0-GGUF/resolve/a02f48bb4f057028298c21fa033da2b30d7742d5/qwen3-reranker-0.6b-q8_0.gguf",
        },
    },
    ArtifactSpec {
        id: "geonames-cities15000",
        group: "geonames",
        target_rel_path: "data/geonames/cities15000_enriched.tsv",
        expected_size_bytes: 3_613_297,
        expected_sha256: "04bb730bfd1bfde0e0c4bc943b73152727114de7d122b1ab6fa76b6944dae7e4",
        source: ArtifactSource::BundledGzip {
            bundled_rel_path: "assets/geonames/cities15000_enriched.tsv.gz",
            bundled_gz_size: 1_280_322,
            bundled_gz_sha256: "dc1c86313f831c7a03b632cc4019049bd887003bd38ed08ae476a9903c974dec",
        },
    },
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArtifactStatus {
    Verified,
    Missing,
    SizeMismatch { actual: u64, expected: u64 },
    HashMismatch { actual: String, expected: String },
}

impl ArtifactStatus {
    pub fn is_verified(&self) -> bool {
        matches!(self, Self::Verified)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactVerification {
    pub id: String,
    pub group: String,
    pub path: PathBuf,
    pub expected_size_bytes: u64,
    pub expected_sha256: String,
    pub status: ArtifactStatus,
}

/// Streams `path` in 1 MiB chunks and computes `(byte_len, lowercase_sha256_hex)`.
pub fn verify_file_sha256(path: &Path) -> Result<(u64, String)> {
    let file =
        File::open(path).with_context(|| format!("Failed to open artifact {}", path.display()))?;
    let mut reader = BufReader::with_capacity(1024 * 1024, file);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    let mut total_bytes: u64 = 0;

    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total_bytes += n as u64;
    }

    Ok((total_bytes, hex::encode(hasher.finalize())))
}

pub fn verify_single_artifact(root_dir: &Path, spec: &ArtifactSpec) -> Result<ArtifactVerification> {
    let path = root_dir.join(spec.target_rel_path);
    let status = match std::fs::metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => ArtifactStatus::Missing,
        Err(e) => return Err(e).with_context(|| format!("Failed to stat {}", path.display())),
        Ok(meta) => {
            let actual_len = meta.len();
            if actual_len != spec.expected_size_bytes {
                ArtifactStatus::SizeMismatch {
                    actual: actual_len,
                    expected: spec.expected_size_bytes,
                }
            } else {
                let (_, actual_sha) = verify_file_sha256(&path)?;
                if actual_sha != spec.expected_sha256 {
                    ArtifactStatus::HashMismatch {
                        actual: actual_sha,
                        expected: spec.expected_sha256.to_string(),
                    }
                } else {
                    ArtifactStatus::Verified
                }
            }
        }
    };

    Ok(ArtifactVerification {
        id: spec.id.to_string(),
        group: spec.group.to_string(),
        path,
        expected_size_bytes: spec.expected_size_bytes,
        expected_sha256: spec.expected_sha256.to_string(),
        status,
    })
}

/// Opt-in eval-only models (`setup --ceiling`): `S7` ceiling and the `S1` baseline. Never part of
/// the default install or of `verify_all_artifacts`, because the product never loads them.
pub const CEILING_ARTIFACTS: &[ArtifactSpec] = &[
    ArtifactSpec {
        id: "bge-m3-q8_0",
        group: "bge-m3",
        target_rel_path: "models/bge-m3/bge-m3-q8_0.gguf",
        expected_size_bytes: 634_553_760,
        expected_sha256: "aa473d51f451a22f0fcf39ba3330c14bed38a385712b1113440f69df4047a173",
        source: ArtifactSource::RemoteHttps {
            url: "https://huggingface.co/ggml-org/bge-m3-Q8_0-GGUF/resolve/9eba04c5d75ba5a1595e45de734d36bef4e5cb98/bge-m3-q8_0.gguf",
        },
    },
    ArtifactSpec {
        id: "qwen3-embedding-4b-q8_0",
        group: "qwen3-embedding",
        target_rel_path: "models/qwen3-embedding/Qwen3-Embedding-4B-Q8_0.gguf",
        expected_size_bytes: 4_279_660_224,
        expected_sha256: "b60ae5ce2dd6a0b77f82cadf21def1f310a3e10cde380ad0081b07a9d416949d",
        source: ArtifactSource::RemoteHttps {
            url: "https://huggingface.co/Qwen/Qwen3-Embedding-4B-GGUF/resolve/f4602530db1d980e16da9d7d3a70294cf5c190be/Qwen3-Embedding-4B-Q8_0.gguf",
        },
    },
];

/// Offline verification of all SHA-256-pinned runtime artifacts.
pub fn verify_all_artifacts(root_dir: &Path) -> Result<Vec<ArtifactVerification>> {
    let mut out = Vec::with_capacity(PINNED_ARTIFACTS.len());
    for spec in PINNED_ARTIFACTS {
        out.push(verify_single_artifact(root_dir, spec)?);
    }
    Ok(out)
}

/// Unpacks a bundled `.gz` artifact offline, verifying both input `.gz` SHA-256 and output SHA-256.
pub fn unpack_bundled_gzip_artifact(root_dir: &Path, spec: &ArtifactSpec) -> Result<PathBuf> {
    let ArtifactSource::BundledGzip {
        bundled_rel_path,
        bundled_gz_size,
        bundled_gz_sha256,
    } = spec.source
    else {
        bail!("Artifact {} is not a BundledGzip source", spec.id);
    };

    let gz_path = root_dir.join(bundled_rel_path);
    let (actual_gz_size, actual_gz_sha) = verify_file_sha256(&gz_path)
        .with_context(|| format!("Bundled archive missing at {}", gz_path.display()))?;
    if actual_gz_size != bundled_gz_size || actual_gz_sha != bundled_gz_sha256 {
        bail!(
            "Bundled archive {} failed integrity check: size={} (expected {}), sha256={} (expected {})",
            gz_path.display(),
            actual_gz_size,
            bundled_gz_size,
            actual_gz_sha,
            bundled_gz_sha256
        );
    }

    let target_path = root_dir.join(spec.target_rel_path);
    if let Some(parent) = target_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp_path = target_path.with_extension("part");

    let gz_file = File::open(&gz_path)?;
    let mut decoder = GzDecoder::new(BufReader::new(gz_file));
    let mut out_file = File::create(&tmp_path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut written: u64 = 0;

    loop {
        let n = decoder.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out_file.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
        written += n as u64;
    }
    out_file.sync_all()?;
    drop(out_file);

    let out_sha = hex::encode(hasher.finalize());
    if written != spec.expected_size_bytes || out_sha != spec.expected_sha256 {
        let _ = std::fs::remove_file(&tmp_path);
        bail!(
            "Unpacked artifact {} failed SHA-256 pin: size={} (expected {}), sha256={} (expected {})",
            spec.id,
            written,
            spec.expected_size_bytes,
            out_sha,
            spec.expected_sha256
        );
    }

    std::fs::rename(&tmp_path, &target_path)?;
    Ok(target_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_entries_have_valid_64_char_sha256_pins() {
        assert_eq!(PINNED_ARTIFACTS.len(), 10);
        for spec in PINNED_ARTIFACTS.iter().chain(CEILING_ARTIFACTS) {
            assert_eq!(spec.expected_sha256.len(), 64, "bad sha for {}", spec.id);
            assert!(
                spec.expected_sha256.chars().all(|c| c.is_ascii_hexdigit()),
                "non-hex sha for {}",
                spec.id
            );
            assert!(spec.expected_size_bytes > 0);
        }
    }
}
