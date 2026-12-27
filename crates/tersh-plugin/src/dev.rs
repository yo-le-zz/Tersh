//! Tools for plugin authors: scaffold, validate, pack and try a plugin.

use crate::install::install_archive;
use crate::store::Store;
use crate::{Error, PluginHandle, Result};
use std::path::Path;
use tersh_core::plugin::Manifest;

fn io(e: std::io::Error) -> Error {
    Error::Invalid(e.to_string())
}

const RUN: &str = r#"#!/bin/sh
echo '{"id":1,"type":"hello","plugin":"@ID@","api":">=1.1.0,<2.0.0"}'
echo '{"id":2,"type":"add_action","name":"hello","title":"Say hello","places":["palette","servers"],"key":"ctrl+g"}'
while IFS= read -r line; do
  case "$line" in
    *'"name":"hello"'*)
      echo '{"id":3,"type":"notify","level":"info","message":"Hello from @ID@"}' ;;
  esac
done
"#;

const PYTHON: &str = r#"#!/usr/bin/env python3
import json, sys

def send(**msg):
    print(json.dumps(msg), flush=True)

send(id=1, type="hello", plugin="@ID@", api=">=1.1.0,<2.0.0")
send(id=2, type="add_action", name="hello", title="Say hello",
     places=["palette", "servers"], key="ctrl+g")
for line in sys.stdin:
    if '"name":"hello"' in line:
        send(id=3, type="notify", level="info", message="Hello from @ID@")
"#;

const RUST: &str = r##"use std::io::BufRead;

fn main() {
    println!(r#"{{"id":1,"type":"hello","plugin":"@ID@","api":">=1.1.0,<2.0.0"}}"#);
    println!(r#"{{"id":2,"type":"add_action","name":"hello","title":"Say hello","places":["palette","servers"],"key":"ctrl+g"}}"#);
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        if line.contains(r#""name":"hello""#) {
            println!(r#"{{"id":3,"type":"notify","level":"info","message":"Hello from @ID@"}}"#);
        }
    }
}
"##;

/// Creates a plugin skeleton in `dir/<id>`. `lang` is `sh`, `python` or `rust`.
/// A Rust plugin must be built and copied to `plugin.bin` before use.
pub fn scaffold(dir: &Path, id: &str, lang: &str) -> Result<()> {
    let (entry, file, code) = match lang {
        "sh" => ("run.sh", "run.sh", RUN),
        "python" => ("run.py", "run.py", PYTHON),
        "rust" => ("plugin.bin", "src/main.rs", RUST),
        _ => return Err(Error::Invalid("language must be sh, python or rust".into())),
    };
    let valid = !id.is_empty()
        && id.len() <= 40
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !valid {
        return Err(Error::Invalid(
            "the id must use a-z, 0-9 and '-' (40 characters max)".into(),
        ));
    }
    let target = dir.join(id);
    std::fs::create_dir(&target).map_err(io)?;
    let manifest = format!(
        "id = \"{id}\"\nname = \"{id}\"\ndescription = \"A new plugin\"\nversion = \"0.1.0\"\n\
         api = \">=1.1.0,<2.0.0\"\nentry = \"{entry}\"\npermissions = [\"ui\"]\n\
         usage = \"Press Ctrl+G on the Servers screen, or choose Say hello with F10.\"\n"
    );
    std::fs::write(target.join("plugin.toml"), manifest).map_err(io)?;
    let run = target.join(file);
    if let Some(parent) = run.parent() {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    std::fs::write(&run, code.replace("@ID@", id)).map_err(io)?;
    if lang == "rust" {
        let cargo = format!(
            "[package]\nname = \"{id}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n"
        );
        std::fs::write(target.join("Cargo.toml"), cargo).map_err(io)?;
    } else {
        #[cfg(unix)]
        std::fs::set_permissions(&run, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .map_err(io)?;
    }
    Ok(())
}

/// Builds the `.tar.gz` of a plugin folder (links are not followed).
pub fn pack(dir: &Path) -> Result<Vec<u8>> {
    let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let mut tar = tar::Builder::new(gz);
    tar.follow_symlinks(false);
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map_err(io)?
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    for path in entries {
        let Some(name) = path.file_name() else {
            continue;
        };
        // Hidden files (.git, .env) never belong in a release.
        // Nor do build folders.
        if name.to_string_lossy().starts_with('.') || name == "target" {
            continue;
        }
        if path.is_dir() {
            tar.append_dir_all(name, &path).map_err(io)?;
        } else {
            tar.append_path_with_name(&path, name).map_err(io)?;
        }
    }
    tar.into_inner().and_then(|g| g.finish()).map_err(io)
}

/// Installs the folder into a throw-away store: the same checks as for users.
pub fn validate(dir: &Path, scratch: &Path) -> Result<Manifest> {
    install_archive(&Store::new(scratch)?, &pack(dir)?)
}

/// Starts the plugin and reports what it asks for during `wait`. Every request
/// is refused: nothing real happens.
pub async fn dry_run(dir: &Path, scratch: &Path, wait: std::time::Duration) -> Result<Vec<String>> {
    let manifest = validate(dir, scratch)?;
    let store = Store::new(scratch)?;
    let approved: Vec<_> = manifest.permissions.iter().copied().collect();
    store.enable(&manifest.id, &approved)?;
    let installed = store
        .get(&manifest.id)
        .ok_or_else(|| Error::Invalid("plugin not installed".into()))?;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let handle = PluginHandle::spawn(&installed, tx).await?;
    let mut seen = vec!["hello accepted".to_string()];
    let end = tokio::time::Instant::now() + wait;
    while let Ok(Some(call)) = tokio::time::timeout_at(end, rx.recv()).await {
        let call: crate::PluginCall = call;
        seen.push(format!("{:?}", call.req).chars().take(200).collect());
        let _ = call
            .reply
            .send(tersh_core::plugin::HostMessage::Ok { data: true.into() });
        if seen.len() > 100 {
            break;
        }
    }
    handle.stop();
    Ok(seen)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_scaffolded_plugin_validates_and_runs() {
        let d = tempfile::tempdir().unwrap();
        scaffold(d.path(), "demo-py", "python").unwrap();
        scaffold(d.path(), "demo-rs", "rust").unwrap();
        scaffold(d.path(), "demo-x", "sh").unwrap();
        assert!(scaffold(d.path(), "../x", "sh").is_err());
        let dir = d.path().join("demo-x");
        let seen = dry_run(
            &dir,
            &d.path().join("scratch"),
            std::time::Duration::from_secs(2),
        )
        .await
        .unwrap();
        assert!(seen.iter().any(|s| s.contains("AddAction")), "{seen:?}");
    }
}
