//! Encrypted per-plugin storage.
//!
//! A random 32-byte master secret lives inside the main Tersh vault. Each
//! plugin gets its own key, derived as `HMAC-SHA256(master, "tersh/plugin-vault/v1/<id>")`,
//! and its own file, authenticated with the plugin id. Plugins never see the
//! key: Tersh performs get/set on their behalf, so one plugin can neither read
//! nor decrypt another plugin's data, and a plugin file copied elsewhere is
//! useless without the Tersh vault.

use crate::vault::Vault;
use crate::{paths, Error, Result};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

pub const MASTER_ID: &str = "tersh.plugin-master";
const MAGIC: &[u8; 4] = b"TPV1";
const MAX_ENTRIES: usize = 1000;
const MAX_VALUE: usize = 256 * 1024;

pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(k.map(|b| b ^ 0x36));
    inner.update(msg);
    let mut outer = Sha256::new();
    outer.update(k.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

pub fn derive_plugin_key(master: &[u8], plugin_id: &str) -> [u8; 32] {
    hmac_sha256(
        master,
        format!("tersh/plugin-vault/v1/{plugin_id}").as_bytes(),
    )
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() & 1 == 1 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// Returns the master secret, creating it (and saving the vault) on first use.
pub fn master_from_vault(v: &mut Vault, vault_file: &Path) -> Result<Zeroizing<Vec<u8>>> {
    if let Some(s) = v.get(MASTER_ID) {
        if let Some(b) = unhex(s.expose()) {
            if b.len() == 32 {
                return Ok(Zeroizing::new(b));
            }
        }
    }
    let mut b = vec![0u8; 32];
    getrandom::fill(&mut b).map_err(|e| Error::Vault(format!("system RNG failure: {e}")))?;
    v.set(MASTER_ID, &hex(&b));
    v.save(vault_file)?;
    Ok(Zeroizing::new(b))
}

pub struct PluginVault {
    path: PathBuf,
    id: String,
    key: Zeroizing<[u8; 32]>,
    entries: BTreeMap<String, String>,
}

impl PluginVault {
    pub fn path_for(dir: &Path, plugin_id: &str) -> PathBuf {
        dir.join(format!("{plugin_id}.bin"))
    }

    pub fn open(dir: &Path, plugin_id: &str, master: &[u8]) -> Result<Self> {
        if plugin_id.is_empty()
            || !plugin_id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        {
            return Err(Error::Invalid("invalid plugin id".into()));
        }
        let key = Zeroizing::new(derive_plugin_key(master, plugin_id));
        let path = Self::path_for(dir, plugin_id);
        let entries = match std::fs::read(&path) {
            Ok(data) => {
                if data.len() < 4 + 24 + 16 || &data[..4] != MAGIC {
                    return Err(Error::Vault("not a plugin vault".into()));
                }
                let cipher = XChaCha20Poly1305::new_from_slice(&*key)
                    .map_err(|e| Error::Vault(e.to_string()))?;
                let nonce =
                    XNonce::try_from(&data[4..28]).map_err(|_| Error::Vault("bad nonce".into()))?;
                let aad = [MAGIC.as_slice(), plugin_id.as_bytes()].concat();
                let plain = Zeroizing::new(
                    cipher
                        .decrypt(
                            &nonce,
                            Payload {
                                msg: &data[28..],
                                aad: &aad,
                            },
                        )
                        .map_err(|_| Error::VaultAuth)?,
                );
                serde_json::from_slice(&plain)
                    .map_err(|e| Error::Vault(format!("corrupted plugin vault: {e}")))?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => return Err(Error::io(&path, e)),
        };
        Ok(Self {
            path,
            id: plugin_id.to_string(),
            key,
            entries,
        })
    }

    pub fn get(&self, k: &str) -> Option<&str> {
        self.entries.get(k).map(String::as_str)
    }
    pub fn keys(&self) -> Vec<&str> {
        self.entries.keys().map(String::as_str).collect()
    }

    pub fn set(&mut self, k: &str, v: &str) -> Result<()> {
        if k.is_empty() || k.len() > 128 {
            return Err(Error::Invalid("key must be 1 to 128 characters".into()));
        }
        if v.len() > MAX_VALUE {
            return Err(Error::Invalid("value is too large".into()));
        }
        if !self.entries.contains_key(k) && self.entries.len() >= MAX_ENTRIES {
            return Err(Error::Invalid("too many entries".into()));
        }
        self.entries.insert(k.to_string(), v.to_string());
        self.save()
    }

    pub fn delete(&mut self, k: &str) -> Result<bool> {
        let had = self.entries.remove(k).is_some();
        if had {
            self.save()?;
        }
        Ok(had)
    }

    fn save(&self) -> Result<()> {
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce)
            .map_err(|e| Error::Vault(format!("system RNG failure: {e}")))?;
        let cipher = XChaCha20Poly1305::new_from_slice(&*self.key)
            .map_err(|e| Error::Vault(e.to_string()))?;
        let plain = Zeroizing::new(
            serde_json::to_vec(&self.entries).map_err(|e| Error::Vault(e.to_string()))?,
        );
        let aad = [MAGIC.as_slice(), self.id.as_bytes()].concat();
        let ct = cipher
            .encrypt(
                &XNonce::try_from(&nonce[..]).map_err(|_| Error::Vault("bad nonce".into()))?,
                Payload {
                    msg: &plain,
                    aad: &aad,
                },
            )
            .map_err(|_| Error::Vault("encryption failed".into()))?;
        if let Some(p) = self.path.parent() {
            std::fs::create_dir_all(p).map_err(|e| Error::io(p, e))?;
        }
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        paths::write_private(&self.path, &out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hexs(b: &[u8]) -> String {
        hex(b)
    }

    #[test]
    fn hmac_matches_rfc4231_case_1() {
        let out = hmac_sha256(&[0x0b; 20], b"Hi There");
        assert_eq!(
            hexs(&out),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
    }

    #[test]
    fn keys_are_per_plugin() {
        assert_ne!(
            derive_plugin_key(&[1; 32], "a"),
            derive_plugin_key(&[1; 32], "b")
        );
        assert_ne!(
            derive_plugin_key(&[1; 32], "a"),
            derive_plugin_key(&[2; 32], "a")
        );
        assert_eq!(
            derive_plugin_key(&[1; 32], "a"),
            derive_plugin_key(&[1; 32], "a")
        );
    }

    #[test]
    fn roundtrip_isolation_and_tampering() {
        let d = tempfile::tempdir().unwrap();
        let master = [9u8; 32];
        let mut a = PluginVault::open(d.path(), "alpha", &master).unwrap();
        a.set("token", "s3cret-value").unwrap();
        let raw = std::fs::read(PluginVault::path_for(d.path(), "alpha")).unwrap();
        assert!(
            !raw.windows(12).any(|w| w == b"s3cret-value"),
            "no plaintext on disk"
        );
        assert_eq!(
            PluginVault::open(d.path(), "alpha", &master)
                .unwrap()
                .get("token"),
            Some("s3cret-value")
        );
        // Another plugin cannot read the file, even renamed to its own name.
        std::fs::copy(
            PluginVault::path_for(d.path(), "alpha"),
            PluginVault::path_for(d.path(), "beta"),
        )
        .unwrap();
        assert!(PluginVault::open(d.path(), "beta", &master).is_err());
        // Wrong master secret.
        assert!(PluginVault::open(d.path(), "alpha", &[1u8; 32]).is_err());
        // Tampering is detected.
        let mut bad = raw.clone();
        let n = bad.len() - 1;
        bad[n] ^= 1;
        std::fs::write(PluginVault::path_for(d.path(), "alpha"), bad).unwrap();
        assert!(PluginVault::open(d.path(), "alpha", &master).is_err());
    }

    #[test]
    fn master_is_created_once_inside_the_vault() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("vault.bin");
        let mut v = Vault::create("correct horse battery").unwrap();
        let a = master_from_vault(&mut v, &f).unwrap();
        let b = master_from_vault(&mut v, &f).unwrap();
        assert_eq!(*a, *b);
        let reopened = Vault::open(&f, "correct horse battery").unwrap();
        assert!(reopened.get(MASTER_ID).is_some());
    }

    #[test]
    fn limits() {
        let d = tempfile::tempdir().unwrap();
        let mut a = PluginVault::open(d.path(), "alpha", &[1; 32]).unwrap();
        assert!(a.set("", "x").is_err());
        assert!(a.set("k", &"x".repeat(300_000)).is_err());
        assert!(PluginVault::open(d.path(), "../evil", &[1; 32]).is_err());
        a.set("k", "v").unwrap();
        assert!(a.delete("k").unwrap() && !a.delete("k").unwrap());
    }
}
