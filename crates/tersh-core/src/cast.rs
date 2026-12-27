//! Terminal session recordings in the asciicast v2 format.

use crate::{Error, Result};
use std::io::Write;
use std::path::Path;
use std::time::Instant;

const MAX_BYTES: u64 = 64 * 1024 * 1024;

pub struct Recorder {
    file: std::io::BufWriter<std::fs::File>,
    start: Instant,
    written: u64,
    /// Bytes of a UTF-8 character split between two packets.
    pending: Vec<u8>,
}

impl Recorder {
    pub fn create(path: &Path, cols: u16, rows: u16) -> Result<Self> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).map_err(|e| Error::io(p, e))?;
        }
        let mut o = std::fs::OpenOptions::new();
        o.create_new(true).write(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let mut file = std::io::BufWriter::new(o.open(path).map_err(|e| Error::io(path, e))?);
        let header = serde_json::json!({"version": 2, "width": cols, "height": rows,
            "timestamp": crate::history::now()});
        writeln!(file, "{header}").map_err(|e| Error::io(path, e))?;
        Ok(Self {
            file,
            start: Instant::now(),
            written: 0,
            pending: Vec::new(),
        })
    }

    /// Records what the server printed. Returns false once the size limit is hit
    /// or the file cannot be written.
    pub fn output(&mut self, data: &[u8]) -> bool {
        self.pending.extend_from_slice(data);
        let cut = match std::str::from_utf8(&self.pending) {
            Ok(_) => self.pending.len(),
            // An incomplete character at the end waits for the next packet.
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => self.pending.len(),
        };
        let text = String::from_utf8_lossy(&self.pending[..cut]).into_owned();
        self.pending.drain(..cut);
        let at = self.start.elapsed().as_secs_f64();
        let line = serde_json::json!([at, "o", text]).to_string();
        self.written += line.len() as u64;
        self.written < MAX_BYTES
            && writeln!(self.file, "{line}").is_ok()
            && self.file.flush().is_ok()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cast {
    pub cols: u16,
    pub rows: u16,
    pub events: Vec<(f64, String)>,
}

pub fn parse(text: &str) -> Result<Cast> {
    let bad = || Error::Invalid("not an asciicast v2 recording".into());
    let mut lines = text.lines();
    let head: serde_json::Value =
        serde_json::from_str(lines.next().ok_or_else(bad)?).map_err(|_| bad())?;
    if head["version"] != 2 {
        return Err(bad());
    }
    let size = |k: &str| head[k].as_u64().unwrap_or(80).clamp(1, 500) as u16;
    let events = lines
        .filter_map(|l| serde_json::from_str::<(f64, String, String)>(l).ok())
        .filter(|e| e.1 == "o" && e.0.is_finite())
        .map(|e| (e.0, e.2))
        .collect();
    Ok(Cast {
        cols: size("width"),
        rows: size("height"),
        events,
    })
}

/// Removes ANSI escape sequences and control characters.
pub fn plain_text(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            match it.next() {
                Some('[') => while it.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                Some(']') => while it.next().is_some_and(|c| c != '\u{7}' && c != '\u{1b}') {},
                _ => {}
            }
        } else if c == '\n' || !c.is_control() {
            out.push(c);
        }
    }
    out
}

/// Lines containing `query`, with the time they were printed.
pub fn search(cast: &Cast, query: &str) -> Vec<(f64, String)> {
    let q = query.to_lowercase();
    let mut found = Vec::new();
    let mut line = String::new();
    for (at, data) in &cast.events {
        for c in plain_text(data).chars() {
            if c != '\n' && line.len() < 4000 {
                line.push(c);
                continue;
            }
            if line.to_lowercase().contains(&q) {
                found.push((*at, line.clone()));
            }
            line.clear();
        }
    }
    if line.to_lowercase().contains(&q) && !line.is_empty() {
        found.push((cast.events.last().map_or(0.0, |e| e.0), line));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_replays_and_searches() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("s.cast");
        let mut r = Recorder::create(&f, 80, 24).unwrap();
        let euro = "€".as_bytes();
        assert!(r.output(b"\x1b[31mhello\x1b[0m "));
        r.output(&euro[..1]);
        r.output(&euro[1..]);
        r.output(b"\r\nbye\n");
        drop(r);
        let c = parse(&std::fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!((c.cols, c.rows), (80, 24));
        assert_eq!(search(&c, "HELLO")[0].1, "hello €");
        assert!(parse("{}").is_err());
    }
}
