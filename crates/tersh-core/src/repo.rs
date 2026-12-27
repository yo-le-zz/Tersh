//! Repository catalogs for themes and plugins, with trust labelling and
//! SHA-256 integrity checks. A catalog is just JSON; being well formed is
//! never treated as a security guarantee.

use crate::config::RepoSource;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Theme,
    Plugin,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    /// Tersh version range supported.
    #[serde(default)]
    pub tersh: String,
    /// Download URL of the artifact.
    pub url: String,
    /// Hex SHA-256 of the artifact.
    pub sha256: String,
    /// Where to read the source before installing.
    #[serde(default)]
    pub source_url: String,
    /// Publisher key and signature (base64 Ed25519), optional.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub publisher: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub signature: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(default)]
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trust {
    Official,
    /// Anything else: show a visible warning before any install.
    Unverified,
}

pub fn trust_of(source: &RepoSource) -> Trust {
    if source.official {
        Trust::Official
    } else {
        Trust::Unverified
    }
}

/// HTTPS only, except plain HTTP towards the local machine (development servers).
pub fn url_allowed(url: &str) -> bool {
    crate::netguard::parse(url)
        .is_some_and(|u| u.https || crate::netguard::is_loopback_host(&u.host))
}

pub const UNVERIFIED_WARNING: &str =
    "UNVERIFIED SOURCE: this repository is not maintained by Tersh. \
Extensions can run code on your machine and reach your servers. Read the source before installing.";

impl Catalog {
    pub fn from_json(s: &str) -> Result<Self> {
        let c: Catalog =
            serde_json::from_str(s).map_err(|e| Error::Invalid(format!("catalog: {e}")))?;
        for e in &c.entries {
            e.validate()?;
        }
        Ok(c)
    }

    pub fn search(&self, q: &str) -> Vec<&Entry> {
        let q = q.to_lowercase();
        self.entries
            .iter()
            .filter(|e| {
                q.is_empty()
                    || e.name.to_lowercase().contains(&q)
                    || e.id.contains(&q)
                    || e.description.to_lowercase().contains(&q)
            })
            .collect()
    }
}

impl Entry {
    pub fn validate(&self) -> Result<()> {
        let id_ok = !self.id.is_empty()
            && self
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
        if !id_ok {
            return Err(Error::Invalid(format!("invalid catalog id '{}'", self.id)));
        }
        crate::version::Version::parse(&self.version)?;
        if !url_allowed(&self.url) {
            return Err(Error::Invalid(format!(
                "'{}': artifacts must be served over https",
                self.id
            )));
        }
        if self.sha256.len() != 64 || !self.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::Invalid(format!("'{}': invalid sha256", self.id)));
        }
        Ok(())
    }

    pub fn compatible_with(&self, tersh_version: &str) -> Result<bool> {
        if self.tersh.is_empty() {
            return Ok(true);
        }
        crate::version::satisfies(tersh_version, &self.tersh)
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Verifies a downloaded artifact against the catalog hash.
/// Checks the signature of a signed entry. Unsigned entries pass here; see
/// `check_publisher` for the pinning of publishers.
pub fn verify_signature(entry: &Entry) -> Result<()> {
    if entry.publisher.is_empty() && entry.signature.is_empty() {
        return Ok(());
    }
    crate::signing::verify(
        &entry.publisher,
        &entry.signature,
        &entry.id,
        &entry.version,
        &entry.sha256,
    )
}

/// Once an extension was installed signed, updates must keep the same publisher.
pub fn check_publisher(pinned: Option<&str>, entry: &Entry) -> Result<()> {
    match pinned {
        Some(p) if p != entry.publisher => Err(Error::Invalid(format!(
            "'{}': the publisher key changed or the signature disappeared; uninstall it first if this is expected",
            entry.id
        ))),
        _ => Ok(()),
    }
}

pub fn verify(entry: &Entry, data: &[u8]) -> Result<()> {
    let got = sha256_hex(data);
    if got.eq_ignore_ascii_case(&entry.sha256) {
        Ok(())
    } else {
        Err(Error::Integrity(format!(
            "'{}': expected {}, got {}",
            entry.id, entry.sha256, got
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(url: &str, sha: &str) -> Entry {
        Entry {
            id: "nord".into(),
            kind: Kind::Theme,
            name: "Nord".into(),
            version: "1.0.0".into(),
            description: String::new(),
            author: String::new(),
            tersh: ">=1.0.0".into(),
            url: url.into(),
            sha256: sha.into(),
            source_url: String::new(),
            publisher: String::new(),
            signature: String::new(),
        }
    }

    #[test]
    fn sha256_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn verify_detects_tampering() {
        let e = entry("https://x/y", &sha256_hex(b"hello"));
        assert!(verify(&e, b"hello").is_ok());
        assert!(matches!(verify(&e, b"hellp"), Err(Error::Integrity(_))));
    }

    #[test]
    fn rejects_http_and_bad_hash() {
        assert!(entry("http://x/y", &"a".repeat(64)).validate().is_err());
        assert!(entry("https://x/y", "zz").validate().is_err());
    }

    #[test]
    fn trust_labels() {
        let off = RepoSource {
            name: "o".into(),
            url: "u".into(),
            official: true,
        };
        let com = RepoSource {
            name: "c".into(),
            url: "u".into(),
            official: false,
        };
        assert_eq!(trust_of(&off), Trust::Official);
        assert_eq!(trust_of(&com), Trust::Unverified);
    }

    #[test]
    fn catalog_parse_and_search() {
        let json = format!(
            r#"{{"entries":[{{"id":"nord","kind":"theme","name":"Nord","version":"1.0.0","url":"https://x/n.toml","sha256":"{}"}}]}}"#,
            "a".repeat(64)
        );
        let c = Catalog::from_json(&json).unwrap();
        assert_eq!(c.search("NOR").len(), 1);
        assert!(c.search("zzz").is_empty());
    }
}
