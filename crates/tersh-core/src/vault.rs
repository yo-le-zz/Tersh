//! Encrypted local vault.
//!
//! File layout: `TERSH2 | m_cost | t_cost | lanes (u32 LE) | salt(16) | nonce(24) | ciphertext`.
//! `TERSH1` files (same without the three parameters) are still readable and are
//! rewritten as `TERSH2` at the next save.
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

const MAGIC_V1: &[u8; 6] = b"TERSH1";
const MAGIC: &[u8; 6] = b"TERSH2";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const HEADER_LEN: usize = 6 + 12 + SALT_LEN + NONCE_LEN;

/// 64 MiB, 3 passes, 1 lane: sensible interactive defaults.
const KDF: [u32; 3] = [64 * 1024, 3, 1];

fn kdf_params([m, t, p]: [u32; 3]) -> Result<Params> {
    // The file is not authenticated yet: bound what it can make us compute.
    if !(8 * 1024..=1024 * 1024).contains(&m) || !(1..=16).contains(&t) || !(1..=16).contains(&p) {
        return Err(Error::Vault("unreasonable key derivation settings".into()));
    }
    Params::new(m, t, p, Some(32)).map_err(|e| Error::Vault(e.to_string()))
}

fn derive(passphrase: &str, salt: &[u8], params: [u32; 3]) -> Result<Zeroizing<[u8; 32]>> {
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, kdf_params(params)?)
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
        let bad = || Error::Vault("not a Tersh vault file".into());
        let (params, fields) = match data.get(..6) {
            Some(m) if m == MAGIC_V1 => (KDF, 6),
            Some(m) if m == MAGIC => {
                let mut p = [0u32; 3];
                for (i, v) in p.iter_mut().enumerate() {
                    let at = 6 + 4 * i;
                    let b = data.get(at..at + 4).ok_or_else(bad)?;
                    *v = u32::from_le_bytes(b.try_into().map_err(|_| bad())?);
                }
                (p, 18)
            }
            _ => return Err(bad()),
        };
        let header_len = fields + SALT_LEN + NONCE_LEN;
        if data.len() < header_len + 16 {
            return Err(bad());
        }
        let (header, ct) = data.split_at(header_len);
        let salt = &header[fields..fields + SALT_LEN];
        let nonce = &header[fields + SALT_LEN..];
        let key = derive(passphrase, salt, params)?;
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
        let key = derive(&self.passphrase, &salt, KDF)?;
        let cipher =
            XChaCha20Poly1305::new_from_slice(&*key).map_err(|e| Error::Vault(e.to_string()))?;
        let mut header = Vec::with_capacity(HEADER_LEN);
        header.extend_from_slice(MAGIC);
        for v in KDF {
            header.extend_from_slice(&v.to_le_bytes());
        }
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

#[cfg(test)]
mod format_tests {
    use super::*;

    #[test]
    fn a_tersh1_vault_is_still_read_and_upgraded() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("v");
        let (salt, nonce) = ([1u8; SALT_LEN], [2u8; NONCE_LEN]);
        let key = derive("passphrase-1", &salt, KDF).unwrap();
        let mut out = MAGIC_V1.to_vec();
        out.extend_from_slice(&salt);
        out.extend_from_slice(&nonce);
        let ct = XChaCha20Poly1305::new_from_slice(&*key)
            .unwrap()
            .encrypt(
                &chacha20poly1305::XNonce::try_from(&nonce[..]).unwrap(),
                Payload {
                    msg: br#"{"id":"secret"}"#,
                    aad: &out,
                },
            )
            .unwrap();
        out.extend_from_slice(&ct);
        std::fs::write(&file, out).unwrap();

        let v = Vault::open(&file, "passphrase-1").unwrap();
        assert_eq!(v.get("id").unwrap().expose(), "secret");
        v.save(&file).unwrap();
        assert!(std::fs::read(&file).unwrap().starts_with(MAGIC));
        assert!(Vault::open(&file, "passphrase-1").is_ok());
    }
}
