//! Encryption for extension keychain values (OAuth tokens).
//!
//! Values live in the library database, encrypted with a random key. The
//! key is kept in the OS keyring (Secret Service on Linux, Credential Manager
//! on Windows), so only one keyring entry is needed and values aren't limited
//! by the keyring's size limits (Credential Manager allows ~2.5 KB, about the
//! size of one OAuth token pair). Without a keyring the key falls back to a
//! file next to the database.

use std::path::{Path, PathBuf};

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, Generate, Key, KeyInit, Payload},
};

const KEYRING_SERVICE: &str = "screentone";
const KEYRING_USER: &str = "extension-keychain";

/// Where the key comes from.
#[derive(Debug, Clone)]
pub enum KeySource {
    /// The OS keyring, falling back to this file if there's no keyring.
    Keyring { fallback_file: PathBuf },
    /// Only this file (tests, or machines without a keyring).
    File(PathBuf),
    /// A key held in memory only. Values can't be read after a restart.
    Ephemeral,
}

/// Where the key ended up being stored, for diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyLocation {
    Keyring,
    File,
    Memory,
}

pub struct Cipher {
    aead: XChaCha20Poly1305,
    location: KeyLocation,
}

impl std::fmt::Debug for Cipher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cipher")
            .field("location", &self.location)
            .finish_non_exhaustive()
    }
}

impl Cipher {
    pub fn open(source: &KeySource) -> std::io::Result<Self> {
        let (key, location) = match source {
            KeySource::Ephemeral => (Key::<XChaCha20Poly1305>::generate(), KeyLocation::Memory),
            KeySource::File(path) => (file_key(path)?, KeyLocation::File),
            KeySource::Keyring { fallback_file } => match keyring_key() {
                Ok(key) => (key, KeyLocation::Keyring),
                Err(e) => {
                    tracing::warn!(
                        "no OS keyring ({e}); keeping the keychain key in {}",
                        fallback_file.display()
                    );
                    (file_key(fallback_file)?, KeyLocation::File)
                }
            },
        };
        Ok(Self {
            aead: XChaCha20Poly1305::new(&key),
            location,
        })
    }

    pub fn location(&self) -> KeyLocation {
        self.location
    }

    /// Encrypts `plain`, bound to `context` (the value's slot), as base64.
    pub fn seal(&self, context: &str, plain: &str) -> String {
        let nonce = XNonce::generate();
        let sealed = self
            .aead
            .encrypt(
                &nonce,
                Payload {
                    msg: plain.as_bytes(),
                    aad: context.as_bytes(),
                },
            )
            .expect("encryption with a valid key can't fail");
        let mut out = nonce.to_vec();
        out.extend_from_slice(&sealed);
        B64.encode(out)
    }

    /// Decrypts a value from [`Cipher::seal`]. `None` if it was sealed with
    /// another key (the keyring entry was removed) or for another slot.
    pub fn open_value(&self, context: &str, sealed: &str) -> Option<String> {
        let bytes = B64.decode(sealed).ok()?;
        if bytes.len() < 24 {
            return None;
        }
        let (nonce, body) = bytes.split_at(24);
        let nonce = XNonce::try_from(nonce).ok()?;
        let plain = self
            .aead
            .decrypt(
                &nonce,
                Payload {
                    msg: body,
                    aad: context.as_bytes(),
                },
            )
            .ok()?;
        String::from_utf8(plain).ok()
    }
}

fn decode_key(text: &str) -> Option<Key<XChaCha20Poly1305>> {
    let bytes = B64.decode(text.trim()).ok()?;
    Key::<XChaCha20Poly1305>::try_from(bytes.as_slice()).ok()
}

fn keyring_key() -> Result<Key<XChaCha20Poly1305>, keyring::Error> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)?;
    match entry.get_password() {
        Ok(text) => {
            if let Some(key) = decode_key(&text) {
                return Ok(key);
            }
            tracing::warn!("the keychain key in the OS keyring is malformed; replacing it");
        }
        Err(keyring::Error::NoEntry) => {}
        Err(e) => return Err(e),
    }
    let key = Key::<XChaCha20Poly1305>::generate();
    entry.set_password(&B64.encode(key))?;
    Ok(key)
}

fn file_key(path: &Path) -> std::io::Result<Key<XChaCha20Poly1305>> {
    if let Ok(text) = std::fs::read_to_string(path) {
        if let Some(key) = decode_key(&text) {
            return Ok(key);
        }
        tracing::warn!("{} is malformed; replacing it", path.display());
    }
    let key = Key::<XChaCha20Poly1305>::generate();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    write_private(path, &B64.encode(key))?;
    Ok(key)
}

#[cfg(unix)]
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(text.as_bytes())
}

#[cfg(not(unix))]
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_binding() {
        let c = Cipher::open(&KeySource::Ephemeral).unwrap();
        let sealed = c.seal("a/k", "{\"token\":\"x\"}");
        assert_eq!(
            c.open_value("a/k", &sealed).as_deref(),
            Some("{\"token\":\"x\"}")
        );
        // Bound to its slot, and to its key.
        assert_eq!(c.open_value("b/k", &sealed), None);
        let other = Cipher::open(&KeySource::Ephemeral).unwrap();
        assert_eq!(other.open_value("a/k", &sealed), None);
        assert_eq!(c.open_value("a/k", "not base64!"), None);
    }

    #[test]
    fn file_key_persists() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key");
        let a = Cipher::open(&KeySource::File(path.clone())).unwrap();
        let sealed = a.seal("s", "v");
        let b = Cipher::open(&KeySource::File(path)).unwrap();
        assert_eq!(b.open_value("s", &sealed).as_deref(), Some("v"));
    }
}
