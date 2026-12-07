//! Connection history, persisted in the data directory (no secrets).

use crate::{paths, Error, Paths, Result};
use serde::{Deserialize, Serialize};

const MAX: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub server_id: String,
    pub name: String,
    pub at: u64,
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct History {
    #[serde(default)]
    pub entries: Vec<Entry>,
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl History {
    pub fn load(p: &Paths) -> Result<Self> {
        let f = p.history_file();
        match std::fs::read_to_string(&f) {
            Ok(s) => toml::from_str(&s).map_err(|e| Error::Config {
                path: f,
                message: e.to_string(),
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(Error::io(f, e)),
        }
    }

    pub fn save(&self, p: &Paths) -> Result<()> {
        p.ensure()?;
        let f = p.history_file();
        let s = toml::to_string_pretty(self).map_err(|e| Error::Config {
            path: f.clone(),
            message: e.to_string(),
        })?;
        paths::write_private(&f, s.as_bytes())
    }

    /// Error text is kept short and never contains secrets (errors come from
    /// the SSH layer, which does not echo credentials).
    pub fn record(&mut self, server_id: &str, name: &str, ok: bool, error: Option<String>) {
        self.entries.push(Entry {
            server_id: server_id.into(),
            name: name.into(),
            at: now(),
            ok,
            error: error.map(|e| e.chars().take(200).collect()),
        });
        if self.entries.len() > MAX {
            let n = self.entries.len() - MAX;
            self.entries.drain(..n);
        }
    }

    /// Most recent first.
    pub fn recent(&self, n: usize) -> Vec<&Entry> {
        self.entries.iter().rev().take(n).collect()
    }

    pub fn last_ok(&self, server_id: &str) -> Option<u64> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.server_id == server_id && e.ok)
            .map(|e| e.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_caps_and_persists() {
        let d = tempfile::tempdir().unwrap();
        let p = Paths::under(d.path());
        let mut h = History::default();
        for i in 0..250 {
            h.record("s", "srv", i % 2 == 0, None);
        }
        assert_eq!(h.entries.len(), MAX);
        h.save(&p).unwrap();
        let back = History::load(&p).unwrap();
        assert_eq!(back.entries.len(), MAX);
        assert_eq!(back.recent(3).len(), 3);
        assert!(back.last_ok("s").is_some());
        assert!(back.last_ok("other").is_none());
    }
}
