//! Plugin installation from a `.tar.gz` (manifest `plugin.toml` at the root).

use crate::{io, Error, Result, Store};
use flate2::read::GzDecoder;
use std::io::Read;
use std::path::Path;
use tersh_core::plugin::Manifest;

const MAX_UNPACKED: u64 = 64 * 1024 * 1024;

/// Finds the entry point inside `dir`; on Windows `.exe` is tried when the bare name is missing.
pub fn resolve_entry(dir: &Path, entry: &str) -> Option<std::path::PathBuf> {
    let p = dir.join(entry);
    if p.is_file() {
        return Some(p);
    }
    if cfg!(windows) {
        let mut s = p.into_os_string();
        s.push(".exe");
        let q = std::path::PathBuf::from(s);
        if q.is_file() {
            return Some(q);
        }
    }
    None
}

/// Extracts regular files and directories only (no links, no devices) and
/// refuses any path that would leave `dest`.
fn extract(bytes: &[u8], dest: &Path) -> Result<()> {
    let limited = GzDecoder::new(bytes).take(MAX_UNPACKED + 1);
    let mut ar = tar::Archive::new(limited);
    ar.set_preserve_permissions(true);
    let mut total = 0u64;
    for entry in ar.entries().map_err(io)? {
        let mut entry = entry.map_err(io)?;
        let kind = entry.header().entry_type();
        if !(kind.is_file() || kind.is_dir()) {
            return Err(Error::Invalid(
                "archive contains links or special files".into(),
            ));
        }
        total += entry.header().size().unwrap_or(0);
        if total > MAX_UNPACKED {
            return Err(Error::Invalid("archive is too large".into()));
        }
        let path = entry.path().map_err(io)?.into_owned();
        if path.is_absolute()
            || path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(Error::Invalid(format!(
                "unsafe path in archive: {}",
                path.display()
            )));
        }
        if !entry.unpack_in(dest).map_err(io)? {
            return Err(Error::Invalid("unsafe path in archive".into()));
        }
    }
    Ok(())
}

/// Installs or updates a plugin. The new version is validated in a temporary
/// folder first; the old one is only replaced once everything checks out.
pub fn install_archive(store: &Store, bytes: &[u8]) -> Result<Manifest> {
    let tmp = store
        .dir
        .join(format!(".tmp-{}", tersh_core::model::new_id()));
    std::fs::create_dir_all(&tmp).map_err(io)?;
    let result = (|| {
        extract(bytes, &tmp)?;
        let text = std::fs::read_to_string(tmp.join("plugin.toml"))
            .map_err(|_| Error::Invalid("plugin.toml missing at the archive root".into()))?;
        let m = Manifest::from_toml(&text)?;
        m.check_api()?;
        if m.entry != "@self" && resolve_entry(&tmp, &m.entry).is_none() {
            return Err(Error::Invalid(format!(
                "entry point '{}' is not in the archive",
                m.entry
            )));
        }
        let target = store.dir.join(&m.id);
        let backup = store.dir.join(format!(".old-{}", m.id));
        let _ = std::fs::remove_dir_all(&backup);
        if target.exists() {
            std::fs::rename(&target, &backup).map_err(io)?;
        }
        if let Err(e) = std::fs::rename(&tmp, &target) {
            if backup.exists() {
                let _ = std::fs::rename(&backup, &target);
            }
            return Err(io(e));
        }
        let _ = std::fs::remove_dir_all(&backup);
        Ok(m)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    result
}

/// Reads the manifest of an archive without installing it (preview).
pub fn preview_archive(bytes: &[u8]) -> Result<Manifest> {
    let mut ar = tar::Archive::new(GzDecoder::new(bytes).take(MAX_UNPACKED));
    for e in ar.entries().map_err(io)? {
        let mut e = e.map_err(io)?;
        if e.path().map_err(io)?.as_ref() == Path::new("plugin.toml")
            || e.path().map_err(io)?.as_ref() == Path::new("./plugin.toml")
        {
            let mut s = String::new();
            e.read_to_string(&mut s).map_err(io)?;
            return Ok(Manifest::from_toml(&s)?);
        }
    }
    Err(Error::Invalid(
        "plugin.toml missing at the archive root".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};

    fn archive(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
        let mut b = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
        for (name, data, mode) in files {
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_mode(*mode);
            h.set_cksum();
            b.append_data(&mut h, name, *data).unwrap();
        }
        b.into_inner().unwrap().finish().unwrap()
    }

    const MANIFEST: &[u8] = b"id='demo'\nname='Demo'\nversion='1.0.0'\napi='>=1.0.0,<2.0.0'\nentry='run.sh'\npermissions=['ui']\n";

    #[test]
    fn install_update_and_preview() {
        let t = tempfile::tempdir().unwrap();
        let s = Store::new(t.path()).unwrap();
        let a = archive(&[
            ("plugin.toml", MANIFEST, 0o644),
            ("run.sh", b"#!/bin/sh\n", 0o755),
        ]);
        assert_eq!(preview_archive(&a).unwrap().id, "demo");
        assert_eq!(install_archive(&s, &a).unwrap().id, "demo");
        assert!(s.get("demo").is_some());
        let v2 = String::from_utf8_lossy(MANIFEST).replace("1.0.0'\napi", "1.0.1'\napi");
        let a2 = archive(&[
            ("plugin.toml", v2.as_bytes(), 0o644),
            ("run.sh", b"#!/bin/sh\n", 0o755),
        ]);
        install_archive(&s, &a2).unwrap();
        assert_eq!(s.get("demo").unwrap().manifest.version, "1.0.1");
        assert!(
            std::fs::read_dir(t.path())
                .unwrap()
                .flatten()
                .all(|e| !e.file_name().to_string_lossy().starts_with('.')),
            "no temp leftovers"
        );
    }

    #[test]
    fn bad_archives_leave_existing_install_untouched() {
        let t = tempfile::tempdir().unwrap();
        let s = Store::new(t.path()).unwrap();
        let good = archive(&[
            ("plugin.toml", MANIFEST, 0o644),
            ("run.sh", b"#!/bin/sh\n", 0o755),
        ]);
        install_archive(&s, &good).unwrap();
        assert!(
            install_archive(&s, &archive(&[("run.sh", b"x", 0o755)])).is_err(),
            "no manifest"
        );
        assert!(
            install_archive(&s, &archive(&[("plugin.toml", MANIFEST, 0o644)])).is_err(),
            "no entry"
        );
        assert!(install_archive(&s, b"not a tarball").is_err());
        let incompat = String::from_utf8_lossy(MANIFEST).replace(">=1.0.0,<2.0.0", ">=9.0.0");
        assert!(install_archive(
            &s,
            &archive(&[
                ("plugin.toml", incompat.as_bytes(), 0o644),
                ("run.sh", b"x", 0o755)
            ])
        )
        .is_err());
        assert_eq!(s.get("demo").unwrap().manifest.version, "1.0.0");
    }

    #[test]
    fn path_traversal_is_refused() {
        let t = tempfile::tempdir().unwrap();
        let s = Store::new(t.path()).unwrap();
        let mut b = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
        let mut h = tar::Header::new_gnu();
        h.set_size(1);
        h.set_mode(0o644);
        let name = b"../escape.txt";
        h.as_old_mut().name[..name.len()].copy_from_slice(name);
        h.set_cksum();
        b.append(&h, &b"x"[..]).unwrap();
        let bytes = b.into_inner().unwrap().finish().unwrap();
        assert!(install_archive(&s, &bytes).is_err());
        assert!(!t.path().parent().unwrap().join("escape.txt").exists());
    }
}
