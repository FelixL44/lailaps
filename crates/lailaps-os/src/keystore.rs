use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

use anyhow::{bail, Context, Result};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

/// The project's old name. Do not rename: the key of existing indexes is stored under it.
pub const DEFAULT_KEYSTORE_SERVICE: &str = "dev.felixlick.indexer-pur";
pub const DEFAULT_KEYSTORE_ACCOUNT: &str = "sqlcipher-master-key-v1";

/// 256-bit master key for `SQLCipher` encryption at rest.
/// Zeroed from process memory automatically on drop and redacted from `Debug` output.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct DbMasterKey([u8; 32]);

impl DbMasterKey {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn generate_random() -> Result<Self> {
        let mut bytes = [0u8; 32];
        getrandom::getrandom(&mut bytes)
            .map_err(|e| anyhow::anyhow!("OS CSPRNG failed to generate 256-bit key: {e}"))?;
        Ok(Self(bytes))
    }

    pub fn from_stored_secret(secret: &[u8]) -> Result<Self> {
        if secret.len() == 32 {
            let mut arr = [0u8; 32];
            arr.copy_from_slice(secret);
            return Ok(Self(arr));
        }
        let trimmed = std::str::from_utf8(secret)
            .context("Stored keystore secret is neither 32 raw bytes nor valid UTF-8 hex")?
            .trim();
        let decoded = hex::decode(trimmed)
            .context("Stored keystore secret is not valid 64-character hex")?;
        if decoded.len() != 32 {
            bail!(
                "Invalid master key length in keystore: expected 32 bytes, got {}",
                decoded.len()
            );
        }
        let mut arr = [0u8; 32];
        arr.copy_from_slice(&decoded);
        Ok(Self(arr))
    }

    /// Formats the key as `x'<64-hex-chars>'` for `SQLCipher` `PRAGMA key`.
    /// Returned string is wrapped in [`Zeroizing`] so temporary hex buffers are scrubbed on drop.
    pub fn to_sqlcipher_raw_hex_literal(&self) -> Zeroizing<String> {
        let hex_encoded = Zeroizing::new(hex::encode(self.0));
        Zeroizing::new(format!("x'{}'", hex_encoded.as_str()))
    }

    pub fn to_hex_secret(&self) -> Zeroizing<String> {
        Zeroizing::new(hex::encode(self.0))
    }
}

impl fmt::Debug for DbMasterKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DbMasterKey([REDACTED-256-BIT])")
    }
}

/// Adapter #4: OS-native secret storage for the `SQLCipher` encryption key.
pub trait Keystore: Send + Sync {
    fn backend_name(&self) -> &'static str;

    fn get_or_create_master_key(&self, service: &str, account: &str) -> Result<DbMasterKey>;

    fn delete_master_key(&self, service: &str, account: &str) -> Result<()>;
}

/// Hermetic in-memory keystore for unit tests and isolated `sandbox-exec` self-tests.
#[derive(Default)]
pub struct InMemoryKeystore {
    entries: Mutex<HashMap<(String, String), [u8; 32]>>,
}

impl InMemoryKeystore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Keystore for InMemoryKeystore {
    fn backend_name(&self) -> &'static str {
        "in-memory-ephemeral"
    }

    fn get_or_create_master_key(&self, service: &str, account: &str) -> Result<DbMasterKey> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| anyhow::anyhow!("InMemoryKeystore mutex poisoned"))?;
        let key_id = (service.to_string(), account.to_string());
        if let Some(existing) = guard.get(&key_id) {
            return Ok(DbMasterKey::from_bytes(*existing));
        }
        let generated = DbMasterKey::generate_random()?;
        guard.insert(key_id, generated.0);
        Ok(generated)
    }

    fn delete_master_key(&self, service: &str, account: &str) -> Result<()> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| anyhow::anyhow!("InMemoryKeystore mutex poisoned"))?;
        if let Some(mut old) = guard.remove(&(service.to_string(), account.to_string())) {
            old.zeroize();
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
pub struct MacOsKeychainKeystore;

#[cfg(target_os = "macos")]
impl Keystore for MacOsKeychainKeystore {
    fn backend_name(&self) -> &'static str {
        "macos-keychain"
    }

    fn get_or_create_master_key(&self, service: &str, account: &str) -> Result<DbMasterKey> {
        use security_framework::passwords::{get_generic_password, set_generic_password};
        const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

        match get_generic_password(service, account) {
            Ok(secret_bytes) => {
                let secret = Zeroizing::new(secret_bytes);
                DbMasterKey::from_stored_secret(&secret)
            }
            Err(err) if err.code() == ERR_SEC_ITEM_NOT_FOUND => {
                let generated = DbMasterKey::generate_random()?;
                let hex_secret = generated.to_hex_secret();
                set_generic_password(service, account, hex_secret.as_bytes()).with_context(
                    || format!("Failed to store SQLCipher key in macOS Keychain ({service}/{account})"),
                )?;
                Ok(generated)
            }
            Err(err) => Err(anyhow::anyhow!(
                "macOS Keychain lookup failed for {service}/{account} (OSStatus {}): {err}",
                err.code()
            )),
        }
    }

    fn delete_master_key(&self, service: &str, account: &str) -> Result<()> {
        use security_framework::passwords::delete_generic_password;
        const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

        match delete_generic_password(service, account) {
            Ok(()) => Ok(()),
            Err(err) if err.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(()),
            Err(err) => Err(anyhow::anyhow!(
                "macOS Keychain delete failed for {service}/{account} (OSStatus {}): {err}",
                err.code()
            )),
        }
    }
}

#[cfg(target_os = "windows")]
pub struct WindowsDpapiKeystore {
    storage_dir: std::path::PathBuf,
}

#[cfg(target_os = "windows")]
impl WindowsDpapiKeystore {
    pub fn new() -> Self {
        let base = dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("lailaps-data")
            .join("keystore");
        Self { storage_dir: base }
    }

    fn blob_path(&self, service: &str, account: &str) -> std::path::PathBuf {
        let safe: String = format!("{service}__{account}")
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        self.storage_dir.join(format!("{safe}.dpapi"))
    }
}

#[cfg(target_os = "windows")]
impl Keystore for WindowsDpapiKeystore {
    fn backend_name(&self) -> &'static str {
        "windows-dpapi"
    }

    fn get_or_create_master_key(&self, service: &str, account: &str) -> Result<DbMasterKey> {
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        };

        std::fs::create_dir_all(&self.storage_dir)?;
        let path = self.blob_path(service, account);

        if path.exists() {
            let mut cipher = std::fs::read(&path)?;
            let in_blob = CRYPT_INTEGER_BLOB {
                cbData: cipher.len() as u32,
                pbData: cipher.as_mut_ptr(),
            };
            let mut out_blob = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: null_mut(),
            };
            // SAFETY: Pointers reference valid stack/heap buffers for synchronous Win32 DPAPI call.
            let ok = unsafe {
                CryptUnprotectData(
                    &in_blob,
                    null_mut(),
                    null(),
                    null_mut(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out_blob,
                )
            };
            if ok == 0 {
                bail!("Windows DPAPI CryptUnprotectData failed for {}", path.display());
            }
            // SAFETY: out_blob.pbData was allocated by CryptUnprotectData with out_blob.cbData bytes.
            let plain = unsafe {
                let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
                let vec = Zeroizing::new(slice.to_vec());
                std::ptr::write_bytes(out_blob.pbData, 0, out_blob.cbData as usize);
                LocalFree(out_blob.pbData as _);
                vec
            };
            return DbMasterKey::from_stored_secret(&plain);
        }

        let generated = DbMasterKey::generate_random()?;
        let mut hex_bytes = Zeroizing::new(generated.to_hex_secret().as_bytes().to_vec());
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: hex_bytes.len() as u32,
            pbData: hex_bytes.as_mut_ptr(),
        };
        let mut out_blob = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        // SAFETY: Valid input/output blobs for synchronous Win32 DPAPI call.
        let ok = unsafe {
            CryptProtectData(
                &in_blob,
                null(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 {
            bail!("Windows DPAPI CryptProtectData failed");
        }
        // SAFETY: out_blob allocated by CryptProtectData.
        let sealed = unsafe {
            let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
            let vec = slice.to_vec();
            LocalFree(out_blob.pbData as _);
            vec
        };
        std::fs::write(&path, sealed)?;
        Ok(generated)
    }

    fn delete_master_key(&self, service: &str, account: &str) -> Result<()> {
        let path = self.blob_path(service, account);
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        Ok(())
    }
}

pub fn default_keystore() -> Box<dyn Keystore> {
    #[cfg(target_os = "macos")]
    {
        Box::new(MacOsKeychainKeystore)
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(WindowsDpapiKeystore::new())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Box::new(InMemoryKeystore::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn master_key_redacts_debug_and_roundtrips_hex() {
        let k1 = DbMasterKey::generate_random().unwrap();
        assert_eq!(format!("{k1:?}"), "DbMasterKey([REDACTED-256-BIT])");
        let hex_sec = k1.to_hex_secret();
        assert_eq!(hex_sec.len(), 64);
        let k2 = DbMasterKey::from_stored_secret(hex_sec.as_bytes()).unwrap();
        assert_eq!(
            k1.to_sqlcipher_raw_hex_literal().as_str(),
            k2.to_sqlcipher_raw_hex_literal().as_str()
        );
    }

    #[test]
    fn in_memory_keystore_persists_and_deletes() {
        let ks = InMemoryKeystore::new();
        let a = ks.get_or_create_master_key("svc", "acct").unwrap();
        let b = ks.get_or_create_master_key("svc", "acct").unwrap();
        assert_eq!(
            a.to_sqlcipher_raw_hex_literal().as_str(),
            b.to_sqlcipher_raw_hex_literal().as_str()
        );
        ks.delete_master_key("svc", "acct").unwrap();
        let c = ks.get_or_create_master_key("svc", "acct").unwrap();
        assert_ne!(
            a.to_sqlcipher_raw_hex_literal().as_str(),
            c.to_sqlcipher_raw_hex_literal().as_str()
        );
    }
}
