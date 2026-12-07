//! Encrypted local vault.
//!
//! File layout: `magic(6) | salt(16) | nonce(24) | ciphertext`.
//! The key comes from the passphrase with Argon2id; encryption is
//! XChaCha20-Poly1305 with the header as associated data. Decrypted values are
//! zeroized when dropped. The passphrase itself can be protected by the OS
//! keystore: see `tersh-ssh`/`tersh-tui` for the keyring integration.

use crate::{paths, Error, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305,
};
use std::collections::BTreeMap;
use std::path::Path;
use zeroize::{Zeroize, Zeroizing};

const MAGIC: &[u8; 6] = b"TERSH1";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const HEADER_LEN: usize = 6 + SALT_LEN + NONCE_LEN;

fn kdf_params() -> Result<Params> {
    // 64 MiB, 3 passes, 1 lane: sensible interactive defaults.
    Params::new(64 * 1024, 3, 1, Some(32)).map_err(|e| Error::Vault(e.to_string()))
}

fn derive(passphrase: &str, salt: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, kdf_params()?)
        .hash_password_into(passphrase.as_bytes(), salt, &mut *key)
        .map_err(|e| Error::Vault(e.to_string()))?;
    Ok(key)
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|e| Error::Vault(format!("system RNG failure: {e}")))?;
    Ok(b)
}

/// A secret value that wipes itself on drop and never prints its content.
pub struct Secret(String);

impl Secret {
    pub fn new(s: impl Into<String>) -> Self {
        Secret(s.into())
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}
impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

pub struct Vault {
    entries: BTreeMap<String, String>,
    passphrase: Zeroizing<String>,
}

impl Vault {
    pub fn create(passphrase: &str) -> Result<Self> {
        if passphrase.chars().count() < 8 {
            return Err(Error::Vault(
                "passphrase must contain at least 8 characters".into(),
            ));
        }
        Ok(Self {
            entries: BTreeMap::new(),
            passphrase: Zeroizing::new(passphrase.to_string()),
        })
    }

    pub fn exists(path: &Path) -> bool {
        path.is_file()
    }

    pub fn open(path: &Path, passphrase: &str) -> Result<Self> {
        let data = std::fs::read(path).map_err(|e| Error::io(path, e))?;
        if data.len() < HEADER_LEN + 16 || &data[..6] != MAGIC {
            return Err(Error::Vault("not a Tersh vault file".into()));
        }
        let (header, ct) = data.split_at(HEADER_LEN);
        let salt = &header[6..6 + SALT_LEN];
        let nonce = &header[6 + SALT_LEN..];
        let key = derive(passphrase, salt)?;
        let cipher =
            XChaCha20Poly1305::new_from_slice(&*key).map_err(|e| Error::Vault(e.to_string()))?;
        let nonce = chacha20poly1305::XNonce::try_from(nonce)
            .map_err(|_| Error::Vault("bad nonce".into()))?;
        let plain = Zeroizing::new(
            cipher
                .decrypt(
                    &nonce,
                    Payload {
                        msg: ct,
                        aad: header,
                    },
                )
                .map_err(|_| Error::VaultAuth)?,
        );
        let entries: BTreeMap<String, String> = serde_json::from_slice(&plain)
            .map_err(|e| Error::Vault(format!("corrupted vault content: {e}")))?;
        Ok(Self {
            entries,
            passphrase: Zeroizing::new(passphrase.to_string()),
        })
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let salt = random::<SALT_LEN>()?;
        let nonce_bytes = random::<NONCE_LEN>()?;
        let key = derive(&self.passphrase, &salt)?;
        let cipher =
            XChaCha20Poly1305::new_from_slice(&*key).map_err(|e| Error::Vault(e.to_string()))?;
        let mut header = Vec::with_capacity(HEADER_LEN);
        header.extend_from_slice(MAGIC);
        header.extend_from_slice(&salt);
        header.extend_from_slice(&nonce_bytes);
        let nonce = chacha20poly1305::XNonce::try_from(&nonce_bytes[..])
            .map_err(|_| Error::Vault("bad nonce".into()))?;
        let plain = Zeroizing::new(
            serde_json::to_vec(&self.entries).map_err(|e| Error::Vault(e.to_string()))?,
        );
        let ct = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: &plain,
                    aad: &header,
                },
            )
            .map_err(|_| Error::Vault("encryption failed".into()))?;
        header.extend_from_slice(&ct);
        paths::write_private(path, &header)
    }

    pub fn set(&mut self, id: &str, value: &str) {
        self.entries.insert(id.to_string(), value.to_string());
    }
    pub fn get(&self, id: &str) -> Option<Secret> {
        self.entries.get(id).map(|v| Secret::new(v.clone()))
    }
    pub fn remove(&mut self, id: &str) -> bool {
        self.entries.remove(id).is_some()
    }
    pub fn ids(&self) -> Vec<&str> {
        self.entries.keys().map(String::as_str).collect()
    }

    pub fn change_passphrase(&mut self, new: &str) -> Result<()> {
        if new.chars().count() < 8 {
            return Err(Error::Vault(
                "passphrase must contain at least 8 characters".into(),
            ));
        }
        self.passphrase = Zeroizing::new(new.to_string());
        Ok(())
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        for v in self.entries.values_mut() {
            v.zeroize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_no_plaintext_on_disk() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("vault.bin");
        let mut v = Vault::create("correct horse battery").unwrap();
        v.set("srv1", "hunter2-super-secret");
        v.save(&f).unwrap();
        let raw = std::fs::read(&f).unwrap();
        assert!(!raw.windows(20).any(|w| w == b"hunter2-super-secret"));
        let back = Vault::open(&f, "correct horse battery").unwrap();
        assert_eq!(back.get("srv1").unwrap().expose(), "hunter2-super-secret");
    }

    #[test]
    fn wrong_passphrase_is_rejected() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("v.bin");
        Vault::create("passphrase-one").unwrap().save(&f).unwrap();
        assert!(matches!(
            Vault::open(&f, "passphrase-two"),
            Err(Error::VaultAuth)
        ));
    }

    #[test]
    fn tampering_is_detected() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("v.bin");
        let mut v = Vault::create("passphrase-one").unwrap();
        v.set("a", "b");
        v.save(&f).unwrap();
        let mut raw = std::fs::read(&f).unwrap();
        let last = raw.len() - 1;
        raw[last] ^= 0xff;
        std::fs::write(&f, raw).unwrap();
        assert!(Vault::open(&f, "passphrase-one").is_err());
    }

    #[test]
    fn short_passphrase_refused_and_debug_hides_secret() {
        assert!(Vault::create("short").is_err());
        assert_eq!(format!("{:?}", Secret::new("x")), "Secret(***)");
    }
}
