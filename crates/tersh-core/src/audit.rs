//! Append-only local audit log. Each entry carries the hash of the previous
//! one, so a changed, removed or reordered line is detected. It does not protect
//! against someone who rewrites the whole file or cuts its end: keep the head
//! hash elsewhere for that.

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub seq: u64,
    pub time: u64,
    pub kind: String,
    pub server: String,
    pub detail: String,
    pub prev: String,
    pub hash: String,
}

impl Entry {
    fn digest(&self) -> String {
        let data = serde_json::json!([
            self.seq,
            self.time,
            self.kind,
            self.server,
            self.detail,
            self.prev
        ]);
        crate::repo::sha256_hex(&Sha256::digest(data.to_string().as_bytes()))
    }
}

pub struct Log {
    path: PathBuf,
    seq: u64,
    head: String,
}

impl Log {
    pub fn open(path: &Path) -> Self {
        let last = read(path, 1).pop();
        Self {
            path: path.to_path_buf(),
            seq: last.as_ref().map_or(0, |e| e.seq),
            head: last.map(|e| e.hash).unwrap_or_default(),
        }
    }

    pub fn append(&mut self, kind: &str, server: &str, detail: &str) -> Result<()> {
        let mut e = Entry {
            seq: self.seq + 1,
            time: crate::history::now(),
            kind: kind.to_string(),
            server: server.to_string(),
            detail: detail.chars().take(2000).collect(),
            prev: self.head.clone(),
            hash: String::new(),
        };
        e.hash = e.digest();
        let line = serde_json::to_string(&e).map_err(|e| Error::Invalid(e.to_string()))?;
        let mut o = std::fs::OpenOptions::new();
        o.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let mut f = o.open(&self.path).map_err(|e| Error::io(&self.path, e))?;
        writeln!(f, "{line}").map_err(|e| Error::io(&self.path, e))?;
        self.seq = e.seq;
        self.head = e.hash;
        Ok(())
    }
}

/// The last `n` readable entries.
pub fn read(path: &Path, n: usize) -> Vec<Entry> {
    let Ok(f) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let mut out = std::collections::VecDeque::new();
    for line in std::io::BufReader::new(f).lines().map_while(|l| l.ok()) {
        if let Ok(e) = serde_json::from_str::<Entry>(&line) {
            out.push_back(e);
            if out.len() > n {
                out.pop_front();
            }
        }
    }
    out.into()
}

/// Number of entries, or the first line that breaks the chain.
pub fn verify(path: &Path) -> Result<u64> {
    let text = std::fs::read_to_string(path).map_err(|e| Error::io(path, e))?;
    let (mut head, mut seq) = (String::new(), 0u64);
    for (i, line) in text.lines().enumerate() {
        let broken = || Error::Invalid(format!("audit log altered at line {}", i + 1));
        let e: Entry = serde_json::from_str(line).map_err(|_| broken())?;
        if e.seq != seq + 1 || e.prev != head || e.digest() != e.hash {
            return Err(broken());
        }
        (head, seq) = (e.hash, e.seq);
    }
    Ok(seq)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_edits_and_removals() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("audit.log");
        let mut log = Log::open(&f);
        for i in 0..3 {
            log.append("exec", "web", &format!("cmd {i}")).unwrap();
        }
        Log::open(&f).append("disconnect", "web", "").unwrap();
        assert_eq!(verify(&f).unwrap(), 4);
        let good = std::fs::read_to_string(&f).unwrap();
        std::fs::write(&f, good.replace("cmd 1", "cmd X")).unwrap();
        assert!(verify(&f).is_err());
        let cut: Vec<&str> = good.lines().filter(|l| !l.contains("cmd 1")).collect();
        std::fs::write(&f, cut.join("\n")).unwrap();
        assert!(verify(&f).is_err());
    }
}
