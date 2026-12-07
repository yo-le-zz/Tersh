//! Host key verification store (trust on first use, explicit confirmation).
//! Format, one entry per line: `host:port algorithm SHA256:fingerprint`.

use crate::{paths, Error, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostCheck {
    /// Fingerprint matches the stored one.
    Trusted,
    /// Never seen: the user must confirm the fingerprint.
    Unknown,
    /// A different key is stored: possible man-in-the-middle, never auto-accept.
    Changed { stored: String },
}

#[derive(Clone)]
pub struct KnownHosts {
    path: PathBuf,
    entries: Vec<(String, String, String)>,
}

fn key(host: &str, port: u16) -> String {
    format!("{host}:{port}")
}

impl KnownHosts {
    pub fn load(path: &Path) -> Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(Error::io(path, e)),
        };
        let entries = text
            .lines()
            .filter_map(|l| {
                let mut p = l.split_whitespace();
                Some((
                    p.next()?.to_string(),
                    p.next()?.to_string(),
                    p.next()?.to_string(),
                ))
            })
            .collect();
        Ok(Self {
            path: path.to_path_buf(),
            entries,
        })
    }

    pub fn check(&self, host: &str, port: u16, algo: &str, fingerprint: &str) -> HostCheck {
        let k = key(host, port);
        let same_algo: Vec<_> = self
            .entries
            .iter()
            .filter(|e| e.0 == k && e.1 == algo)
            .collect();
        if same_algo.iter().any(|e| e.2 == fingerprint) {
            return HostCheck::Trusted;
        }
        if let Some(e) = same_algo.first() {
            return HostCheck::Changed {
                stored: e.2.clone(),
            };
        }
        // Same host known under another algorithm: still a different identity claim.
        if let Some(e) = self.entries.iter().find(|e| e.0 == k) {
            return HostCheck::Changed {
                stored: e.2.clone(),
            };
        }
        HostCheck::Unknown
    }

    /// Records a key after explicit user approval. Replaces any previous
    /// entry for the host (used after the user confirmed a changed key).
    pub fn trust(&mut self, host: &str, port: u16, algo: &str, fingerprint: &str) -> Result<()> {
        if [host, algo, fingerprint]
            .iter()
            .any(|s| s.is_empty() || s.chars().any(char::is_whitespace))
        {
            return Err(Error::Invalid("invalid host key entry".into()));
        }
        let k = key(host, port);
        self.entries.retain(|e| e.0 != k);
        self.entries
            .push((k, algo.to_string(), fingerprint.to_string()));
        self.save()
    }

    pub fn forget(&mut self, host: &str, port: u16) -> Result<()> {
        let k = key(host, port);
        self.entries.retain(|e| e.0 != k);
        self.save()
    }

    fn save(&self) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
        }
        let mut s = String::new();
        for (h, a, f) in &self.entries {
            s.push_str(&format!("{h} {a} {f}\n"));
        }
        paths::write_private(&self.path, s.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tofu_flow() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("kh");
        let mut kh = KnownHosts::load(&f).unwrap();
        assert_eq!(
            kh.check("h", 22, "ssh-ed25519", "SHA256:a"),
            HostCheck::Unknown
        );
        kh.trust("h", 22, "ssh-ed25519", "SHA256:a").unwrap();
        assert_eq!(
            kh.check("h", 22, "ssh-ed25519", "SHA256:a"),
            HostCheck::Trusted
        );
        assert!(matches!(
            kh.check("h", 22, "ssh-ed25519", "SHA256:b"),
            HostCheck::Changed { .. }
        ));
        let again = KnownHosts::load(&f).unwrap();
        assert_eq!(
            again.check("h", 22, "ssh-ed25519", "SHA256:a"),
            HostCheck::Trusted
        );
    }

    #[test]
    fn other_port_is_other_host() {
        let d = tempfile::tempdir().unwrap();
        let mut kh = KnownHosts::load(&d.path().join("kh")).unwrap();
        kh.trust("h", 22, "ssh-ed25519", "SHA256:a").unwrap();
        assert_eq!(
            kh.check("h", 2222, "ssh-ed25519", "SHA256:a"),
            HostCheck::Unknown
        );
    }
}
