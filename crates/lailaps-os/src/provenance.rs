use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloudStubState {
    /// File bytes are materialized locally on disk and safe to open/read.
    LocalFull,
    /// Cloud placeholder/dataless stub (iCloud `SF_DATALESS` or OneDrive `RECALL_ON_DATA_ACCESS`).
    /// Must NEVER have its file body opened during background indexing!
    CloudPlaceholder { provider: String },
}

impl CloudStubState {
    pub fn is_cloud_stub(&self) -> bool {
        matches!(self, Self::CloudPlaceholder { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileProvenance {
    pub cloud_state: CloudStubState,
    pub where_from_urls: Vec<String>,
    pub origin_domain: Option<String>,
}

/// Adapter #3: OS provenance reader & cloud-stub hydration guard.
pub trait ProvenanceReader: Send + Sync {
    fn backend_name(&self) -> &'static str;

    /// Inspects cloud-stub flags and download origin metadata *without* triggering cloud hydration.
    fn inspect(&self, path: &Path) -> Result<FileProvenance>;
}

pub struct NativeProvenanceReader;

impl ProvenanceReader for NativeProvenanceReader {
    fn backend_name(&self) -> &'static str {
        #[cfg(target_os = "macos")]
        {
            "macos-xattr-sf-dataless"
        }
        #[cfg(target_os = "windows")]
        {
            "windows-ads-recall-guard"
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            "generic-local"
        }
    }

    fn inspect(&self, path: &Path) -> Result<FileProvenance> {
        let meta = std::fs::symlink_metadata(path)
            .with_context(|| format!("Failed to stat metadata for {}", path.display()))?;

        #[cfg(target_os = "macos")]
        {
            use std::os::macos::fs::MetadataExt;
            // XNU <sys/stat.h>: #define SF_DATALESS 0x40000000
            const MACOS_SF_DATALESS: u32 = 0x4000_0000;
            let cloud_state = if (meta.st_flags() & MACOS_SF_DATALESS) != 0 {
                CloudStubState::CloudPlaceholder {
                    provider: "icloud_dataless".to_string(),
                }
            } else {
                CloudStubState::LocalFull
            };

            // Reading xattr with XATTR_NOFOLLOW reads inode metadata without opening/hydrating data forks.
            let where_from_urls = read_macos_where_froms(path).unwrap_or_default();
            let origin_domain = where_from_urls.iter().find_map(|u| extract_domain(u));
            return Ok(FileProvenance {
                cloud_state,
                where_from_urls,
                origin_domain,
            });
        }

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
            const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
            const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;

            let attrs = meta.file_attributes();
            let is_stub = (attrs
                & (FILE_ATTRIBUTE_OFFLINE
                    | FILE_ATTRIBUTE_RECALL_ON_OPEN
                    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS))
                != 0;
            if is_stub {
                return Ok(FileProvenance {
                    cloud_state: CloudStubState::CloudPlaceholder {
                        provider: "onedrive_cloud_file".to_string(),
                    },
                    where_from_urls: Vec::new(),
                    origin_domain: None,
                });
            }

            let where_from_urls = read_windows_zone_identifier(path).unwrap_or_default();
            let origin_domain = where_from_urls.iter().find_map(|u| extract_domain(u));
            return Ok(FileProvenance {
                cloud_state: CloudStubState::LocalFull,
                where_from_urls,
                origin_domain,
            });
        }

        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = meta;
            Ok(FileProvenance {
                cloud_state: CloudStubState::LocalFull,
                where_from_urls: Vec::new(),
                origin_domain: None,
            })
        }
    }
}

pub fn default_provenance_reader() -> Box<dyn ProvenanceReader> {
    Box::new(NativeProvenanceReader)
}

#[cfg(target_os = "macos")]
fn read_macos_where_froms(path: &Path) -> Option<Vec<String>> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let attr_name = CString::new("com.apple.metadata:kMDItemWhereFroms").ok()?;

    // SAFETY: getxattr with null buffer queries attribute byte size without following symlinks.
    let len = unsafe {
        libc::getxattr(
            c_path.as_ptr(),
            attr_name.as_ptr(),
            std::ptr::null_mut(),
            0,
            0,
            libc::XATTR_NOFOLLOW,
        )
    };
    if len <= 0 || len > 65_536 {
        return None;
    }

    let mut buf = vec![0u8; len as usize];
    // SAFETY: buf is allocated to `len` bytes.
    let read_len = unsafe {
        libc::getxattr(
            c_path.as_ptr(),
            attr_name.as_ptr(),
            buf.as_mut_ptr().cast(),
            buf.len(),
            0,
            libc::XATTR_NOFOLLOW,
        )
    };
    if read_len <= 0 {
        return None;
    }
    buf.truncate(read_len as usize);
    Some(extract_urls_from_plist_or_text(&buf))
}

#[cfg(target_os = "windows")]
fn read_windows_zone_identifier(path: &Path) -> Option<Vec<String>> {
    let mut ads = path.as_os_str().to_os_string();
    ads.push(":Zone.Identifier");
    let content = std::fs::read_to_string(ads).ok()?;
    Some(parse_zone_identifier_urls(&content))
}

pub fn parse_zone_identifier_urls(content: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        for prefix in ["HostUrl=", "ReferrerUrl="] {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                let url = rest.trim();
                if (url.starts_with("http://") || url.starts_with("https://"))
                    && !urls.iter().any(|u| u == url)
                {
                    urls.push(url.to_string());
                }
            }
        }
    }
    urls
}

/// Extracts `http://` and `https://` URLs from macOS binary plists (`bplist00`), XML plists, or UTF-8 strings.
pub fn extract_urls_from_plist_or_text(raw: &[u8]) -> Vec<String> {
    let mut urls = Vec::new();
    let mut i = 0;
    while i + 8 <= raw.len() {
        let is_https = raw[i..].starts_with(b"https://");
        let is_http = !is_https && raw[i..].starts_with(b"http://");
        if is_https || is_http {
            let start = i;
            let mut end = start;
            while end < raw.len() {
                let b = raw[end];
                // Stop on control chars, whitespace, XML tag delimiters, quotes, or binary plist markers
                if b <= 0x20 || b >= 0x7f || matches!(b, b'<' | b'>' | b'"' | b'\'') {
                    break;
                }
                end += 1;
            }
            if let Ok(s) = std::str::from_utf8(&raw[start..end]) {
                if s.len() > 10 && !urls.iter().any(|u| u == s) {
                    urls.push(s.to_string());
                }
            }
            i = end;
        } else {
            i += 1;
        }
    }
    urls
}

pub fn extract_domain(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host_port = rest.split(['/', '?', '#']).next()?;
    let host = host_port.rsplit('@').next()?.split(':').next()?.trim();
    if host.is_empty() || !host.contains('.') {
        return None;
    }
    Some(host.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_urls_and_domains_from_plist_and_zone_identifier() {
        let fake_bplist = b"bplist00\xd1\x01\x02_\x10$https://siiiau.udg.mx/certificado.pdf\x00_\x10\x1ahttps://udg.mx/portal/login\x08";
        let urls = extract_urls_from_plist_or_text(fake_bplist);
        assert_eq!(
            urls,
            vec![
                "https://siiiau.udg.mx/certificado.pdf",
                "https://udg.mx/portal/login"
            ]
        );
        assert_eq!(
            extract_domain(&urls[0]).as_deref(),
            Some("siiiau.udg.mx")
        );

        let zone = "[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://uni-guadalajara.mx/\r\nHostUrl=https://cdn.uni-guadalajara.mx/scan_0034.pdf\r\n";
        let z_urls = parse_zone_identifier_urls(zone);
        assert_eq!(z_urls.len(), 2);
        assert_eq!(
            extract_domain(&z_urls[0]).as_deref(),
            Some("uni-guadalajara.mx")
        );
    }

    #[test]
    fn native_provenance_reader_inspects_local_file() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), b"hello").unwrap();
        let reader = default_provenance_reader();
        let prov = reader.inspect(tmp.path()).unwrap();
        assert_eq!(prov.cloud_state, CloudStubState::LocalFull);
    }
}
