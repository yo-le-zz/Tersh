//! Command line tools: profiles and plugin development.

use std::path::Path;
use tersh_core::Paths;
use tersh_plugin::dev;

const HELP: &str = "Usage:
  tersh [--profile NAME]          start the interface (a profile has its own servers and settings)
  tersh plugin new ID [sh|python|rust]  create a plugin skeleton in ./ID
  tersh plugin validate DIR       check a plugin like an installation would
  tersh plugin test DIR           start it and show what it asks for (everything is simulated)
  tersh plugin pack DIR FILE      build the .tar.gz and print its SHA-256
  tersh plugin keygen FILE        create a signing key (keep it secret)
  tersh plugin sign KEY DIR FILE  pack and print the signed catalog fields";

fn sign(key: &str, dir: &Path, file: &Path) -> Result<(), String> {
    let scratch = scratch()?;
    let m = dev::validate(dir, &scratch).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&scratch);
    let data = dev::pack(dir).map_err(|e| e.to_string())?;
    let sha = tersh_core::repo::sha256_hex(&data);
    std::fs::write(file, data).map_err(|e| e.to_string())?;
    let secret = std::fs::read_to_string(key).map_err(|e| e.to_string())?;
    let (signature, publisher) =
        tersh_core::signing::sign(&secret, &m.id, &m.version, &sha).map_err(|e| e.to_string())?;
    println!(
        "{}",
        serde_json::json!({ "id": m.id, "version": m.version, "sha256": sha,
            "publisher": publisher, "signature": signature })
    );
    Ok(())
}

/// A private, new temporary folder.
fn scratch() -> Result<std::path::PathBuf, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("tersh-dev-{}-{nanos}", std::process::id()));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

pub fn plugin(args: &[String], rt: &tokio::runtime::Handle) -> Result<(), String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let text = |e: tersh_plugin::Error| e.to_string();
    match args[..] {
        ["new", id] | ["new", id, _] => {
            let lang = args.get(2).copied().unwrap_or("sh");
            dev::scaffold(Path::new("."), id, lang).map_err(text)?;
            println!("created ./{id}");
        }
        ["validate", dir] => {
            let s = scratch()?;
            let m = dev::validate(Path::new(dir), &s).map_err(text);
            let _ = std::fs::remove_dir_all(&s);
            let m = m?;
            println!("{} {} is valid", m.id, m.version);
        }
        ["test", dir] => {
            let s = scratch()?;
            let seen = rt.block_on(dev::dry_run(
                Path::new(dir),
                &s,
                std::time::Duration::from_secs(3),
            ));
            let _ = std::fs::remove_dir_all(&s);
            for line in seen.map_err(text)? {
                println!("{}", crate::contrib::clean(&line, 200));
            }
        }
        ["pack", dir, file] => {
            let data = dev::pack(Path::new(dir)).map_err(text)?;
            let s = scratch()?;
            let m = dev::validate(Path::new(dir), &s).map_err(text);
            let _ = std::fs::remove_dir_all(&s);
            let m = m?;
            let entry = serde_json::json!({ "id": m.id, "kind": "plugin", "name": m.name,
                "version": m.version, "description": m.description, "url": "",
                "sha256": tersh_core::repo::sha256_hex(&data) });
            std::fs::write(file, data).map_err(|e| e.to_string())?;
            println!("{entry}");
        }
        ["keygen", file] => {
            let (secret, public) = tersh_core::signing::keygen().map_err(|e| e.to_string())?;
            if Path::new(file).exists() {
                return Err("the file already exists".into());
            }
            tersh_core::paths::write_private(Path::new(file), secret.as_bytes())
                .map_err(|e| e.to_string())?;
            println!("public key: {public}");
        }
        ["sign", key, dir, file] => sign(key, Path::new(dir), Path::new(file))?,
        _ => println!("{HELP}"),
    }
    Ok(())
}

/// Paths of a named profile, kept inside the usual folders.
pub fn profile(name: &str) -> Result<Paths, String> {
    let ok = !name.is_empty()
        && name.len() <= 40
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !ok {
        return Err("a profile name uses letters, digits, '-' and '_'".into());
    }
    let base = Paths::discover().map_err(|e| e.to_string())?;
    Ok(Paths {
        config_dir: base.config_dir.join("profiles").join(name),
        data_dir: base.data_dir.join("profiles").join(name),
    })
}

pub fn help() {
    println!("{HELP}");
}
