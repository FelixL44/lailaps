//! FEL-226: the search index at rest. Every index file is sealed with XChaCha20-Poly1305 under a
//! key derived (HKDF-SHA256) from the SQLCipher master key in Keychain/DPAPI, so without that key
//! the files reveal neither paths nor text. The file name is the associated data: a sealed file
//! renamed or swapped for another one fails to open.

use std::io::Read;
use std::ops::{Deref, Range};
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use chacha20poly1305::aead::{Aead, AeadCore, AeadInPlace, KeyInit, OsRng, Payload};
use chacha20poly1305::{Tag, XChaCha20Poly1305, XNonce};
use lailaps_os::DbMasterKey;
use memmap2::MmapMut;
use zeroize::Zeroizing;

const MAGIC: &[u8] = b"IXPS1";
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;

pub struct IndexKey(Zeroizing<[u8; 32]>);

impl IndexKey {
    pub fn derive(master: &DbMasterKey) -> Self {
        let ikm = master.to_hex_secret();
        let mut okm = Zeroizing::new([0u8; 32]);
        hkdf::Hkdf::<sha2::Sha256>::new(None, ikm.as_bytes())
            // The old project name is part of the key: another string locks out every existing index.
            .expand(b"indexer-pur search index v1", okm.as_mut())
            .expect("32 bytes is a valid HKDF-SHA256 output length");
        Self(okm)
    }

    /// A throwaway key for tests and `--ephemeral-key` runs.
    pub fn ephemeral() -> Result<Self> {
        Ok(Self::derive(&DbMasterKey::generate_random()?))
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new(self.0.as_ref().into())
    }

    pub fn seal(&self, label: &str, plain: &[u8]) -> Result<Vec<u8>> {
        let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
        let ct = self
            .cipher()
            .encrypt(
                &nonce,
                Payload {
                    msg: plain,
                    aad: label.as_bytes(),
                },
            )
            .map_err(|_| anyhow!("encrypting {label} failed"))?;
        Ok([MAGIC, nonce.as_slice(), &ct].concat())
    }

    /// Decrypts `sealed` where it lies and returns the range of the plaintext in it.
    fn open_in_place(&self, label: &str, sealed: &mut [u8]) -> Result<Range<usize>> {
        let Some(rest) = sealed.strip_prefix(MAGIC) else {
            bail!("{label} is not an encrypted index file (built before FEL-226?)");
        };
        anyhow::ensure!(rest.len() >= NONCE_LEN + TAG_LEN, "{label} is truncated");
        let plain = MAGIC.len() + NONCE_LEN..sealed.len() - TAG_LEN;
        let nonce = *XNonce::from_slice(&sealed[MAGIC.len()..plain.start]);
        let tag = *Tag::from_slice(&sealed[plain.end..]);
        self.cipher()
            .decrypt_in_place_detached(&nonce, label.as_bytes(), &mut sealed[plain.clone()], &tag)
            .map_err(|_| anyhow!("{label}: wrong key or damaged file"))?;
        Ok(plain)
    }

    /// Seals `plain` into `path` atomically (temp file + rename); the file name is the label.
    pub fn write_file(&self, path: &Path, plain: &[u8]) -> Result<()> {
        let label = label_of(path)?;
        let tmp = path.with_file_name(format!("{label}.tmp"));
        std::fs::write(&tmp, self.seal(label, plain)?)
            .with_context(|| format!("write {}", tmp.display()))?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn read_file(&self, path: &Path) -> Result<Plain> {
        let read = || -> std::io::Result<(MmapMut, usize)> {
            let mut file = std::fs::File::open(path)?;
            let len = usize::try_from(file.metadata()?.len()).map_err(std::io::Error::other)?;
            let mut buf = MmapMut::map_anon(len.max(1))?;
            file.read_exact(&mut buf[..len])?;
            Ok((buf, len))
        };
        let (mut buf, len) = read().with_context(|| format!("read {}", path.display()))?;
        let plain = self.open_in_place(label_of(path)?, &mut buf[..len])?;
        Ok(Plain(buf, plain))
    }
}

/// A decrypted file, in memory of its own (anonymous, never backed by a file). On drop it goes back
/// to the system at once; macOS malloc kept 300 MB of such buffers after loading a 50k-file index.
pub struct Plain(MmapMut, Range<usize>);

impl Deref for Plain {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0[self.1.clone()]
    }
}

fn label_of(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|n| n.to_str())
        .with_context(|| format!("bad index file name {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_files_need_the_key_and_their_own_name() {
        let key = IndexKey::ephemeral().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("hybrid.json");
        key.write_file(&a, b"Geheimordner/kanarienvogel.txt")
            .unwrap();
        let on_disk = std::fs::read(&a).unwrap();
        assert!(!on_disk.windows(12).any(|w| w == b"Geheimordner"));
        assert_eq!(
            &key.read_file(&a).unwrap()[..],
            b"Geheimordner/kanarienvogel.txt"
        );

        assert!(
            IndexKey::ephemeral().unwrap().read_file(&a).is_err(),
            "other key"
        );
        let b = dir.path().join("roots.json");
        std::fs::copy(&a, &b).unwrap();
        assert!(key.read_file(&b).is_err(), "renamed file");
        let mut flipped = on_disk.clone();
        *flipped.last_mut().unwrap() ^= 1;
        assert!(key.open_in_place("hybrid.json", &mut flipped).is_err(), "tampered");
        assert!(
            key.open_in_place("hybrid.json", &mut b"{\"plain\":1}".to_vec()).is_err(),
            "legacy plaintext"
        );
        assert!(key.open_in_place("hybrid.json", &mut MAGIC.to_vec()).is_err(), "truncated");
    }

    #[test]
    fn same_master_key_same_index_key() {
        let m = DbMasterKey::from_bytes([7; 32]);
        let mut sealed = IndexKey::derive(&m).seal("x", b"abc").unwrap();
        let plain = IndexKey::derive(&m.clone()).open_in_place("x", &mut sealed).unwrap();
        assert_eq!(&sealed[plain], b"abc");
    }
}
