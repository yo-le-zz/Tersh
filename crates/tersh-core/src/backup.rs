//! Encrypted backup of the whole setup, restored part by part.

use crate::vault::Vault;
use crate::{b64, paths, Error, Paths, Result};
use std::path::{Path, PathBuf};

/// Restored when no part is named; `plugins` must be asked for.
pub const PARTS: [&str; 4] = ["servers", "config", "themes", "secrets"];

fn location(p: &Paths, name: &str) -> Option<(&'static str, PathBuf)> {
    Some(match name {
        "servers.toml" => ("servers", p.servers_file()),
        "config.toml" => ("config", p.config_file()),
        "known_hosts" => ("servers", p.known_hosts_file()),
        "vault.bin" => ("secrets", p.vault_file()),
        _ if name.starts_with("plugins/") => ("plugins", plugin_file(p, name)?),
        _ => {
            let file = name.strip_prefix("themes/")?;
            let plain = !file.starts_with('.')
                && file.ends_with(".toml")
                && file
                    .chars()
                    .all(|c| c.is_alphanumeric() || "-_. ".contains(c));
            ("themes", plain.then(|| p.themes_dir().join(file))?)
        }
    })
}

/// `plugins/<id>/<file>` or `plugins/<id>/<folder>/<file>`, plain names only.
fn plugin_file(p: &Paths, name: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = name.strip_prefix("plugins/")?.split('/').collect();
    let plain = |s: &&str| {
        !s.is_empty()
            && !s.starts_with('.')
            && s.chars().all(|c| c.is_alphanumeric() || "-_. ".contains(c))
    };
    ((2..=3).contains(&parts.len()) && parts.iter().all(plain))
        .then(|| parts.iter().fold(p.plugins_dir(), |d, s| d.join(s)))
}

/// Files of the installed plugins. Which ones are enabled is not saved: the
/// permissions are approved again after a restore.
fn plugin_names(p: &Paths) -> Vec<String> {
    let mut out = Vec::new();
    let mut dirs = vec![(p.plugins_dir(), String::from("plugins"), 0)];
    while let Some((dir, prefix, depth)) = dirs.pop() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = format!("{prefix}/{}", e.file_name().to_string_lossy());
            match e.file_type() {
                Ok(t) if t.is_dir() && depth < 2 => dirs.push((e.path(), name, depth + 1)),
                Ok(t) if t.is_file() && depth > 0 => out.push(name),
                _ => {}
            }
        }
    }
    out
}

/// Writes every existing file of the setup into `dest`, encrypted.
pub fn create(p: &Paths, passphrase: &str, dest: &Path) -> Result<usize> {
    let mut names: Vec<String> = ["servers.toml", "config.toml", "known_hosts", "vault.bin"]
        .map(String::from)
        .into();
    for entry in std::fs::read_dir(p.themes_dir())
        .into_iter()
        .flatten()
        .flatten()
    {
        names.push(format!("themes/{}", entry.file_name().to_string_lossy()));
    }
    names.extend(plugin_names(p));
    let mut vault = Vault::create(passphrase)?;
    let mut n = 0;
    for name in names {
        let Some((_, path)) = location(p, &name) else {
            continue;
        };
        match std::fs::read(&path) {
            Ok(data) => {
                vault.set(&name, &b64::encode(&data, true));
                n += 1;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(Error::io(&path, e)),
        }
    }
    vault.save(dest)?;
    Ok(n)
}

#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub restored: Vec<String>,
    /// Already there and `overwrite` was off.
    pub kept: Vec<String>,
}

pub fn restore(
    p: &Paths,
    passphrase: &str,
    file: &Path,
    parts: &[&str],
    overwrite: bool,
) -> Result<Report> {
    let vault = Vault::open(file, passphrase)?;
    let mut report = Report::default();
    for name in vault.ids() {
        // Only known names are written: the archive cannot choose a path.
        let Some((part, path)) = location(p, name) else {
            continue;
        };
        if !parts.contains(&part) {
            continue;
        }
        if path.exists() && !overwrite {
            report.kept.push(name.to_string());
            continue;
        }
        let data = vault
            .get(name)
            .and_then(|v| b64::decode(v.expose()))
            .ok_or_else(|| Error::Vault(format!("damaged entry '{name}' in the backup")))?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
        }
        paths::write_private(&path, &data)?;
        // Scripts must stay runnable.
        #[cfg(unix)]
        if part == "plugins" && data.starts_with(b"#!") {
            std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o700))
                .map_err(|e| Error::io(&path, e))?;
        }
        report.restored.push(name.to_string());
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_files_cannot_leave_the_plugin_folder() {
        let p = Paths::under(std::path::Path::new("/x"));
        assert!(plugin_file(&p, "plugins/a/run.sh").is_some());
        for bad in [
            "plugins/../a",
            "plugins/a/../../b",
            "plugins/state.toml",
            "plugins/a/.env",
        ] {
            assert!(plugin_file(&p, bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn restores_only_the_chosen_parts() {
        let d = tempfile::tempdir().unwrap();
        let a = Paths::under(&d.path().join("a"));
        let b = Paths::under(&d.path().join("b"));
        a.ensure().unwrap();
        b.ensure().unwrap();
        std::fs::write(a.servers_file(), "servers").unwrap();
        std::fs::write(a.config_file(), "config").unwrap();
        let file = d.path().join("x.tbk");
        assert_eq!(create(&a, "passphrase-1", &file).unwrap(), 2);
        assert!(restore(&b, "wrong-passphrase", &file, &PARTS, true).is_err());
        let r = restore(&b, "passphrase-1", &file, &["servers"], false).unwrap();
        assert_eq!(r.restored, ["servers.toml"]);
        assert!(!b.config_file().exists());
        let r = restore(&b, "passphrase-1", &file, &["servers"], false).unwrap();
        assert_eq!(r.kept, ["servers.toml"]);
    }
}
