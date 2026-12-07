//! Pure helpers (formatting, input validation) kept separate for testing.

use tersh_core::model::{new_id, Auth, Server};

pub fn human_bytes(n: f64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (n.max(0.0), 0);
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{v:.0} {}", U[i])
    } else {
        format!("{v:.1} {}", U[i])
    }
}

pub fn human_duration(secs: u64) -> String {
    let (d, h, m) = (secs / 86400, secs % 86400 / 3600, secs % 3600 / 60);
    match (d, h) {
        (0, 0) => format!("{m}m"),
        (0, _) => format!("{h}h {m}m"),
        _ => format!("{d}d {h}h {m}m"),
    }
}

/// A remote file name is untrusted input: refuse anything that could leave
/// the local download directory.
pub fn safe_local_name(name: &str) -> Option<&str> {
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\\', '\0'])
        || name.contains(':');
    (!bad).then_some(name)
}

pub fn join_remote(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

pub fn parent_remote(dir: &str) -> String {
    let t = dir.trim_end_matches('/');
    match t.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => t[..i].to_string(),
    }
}

/// Server plus the secrets that must go to the vault (id, value).
pub struct NewServer {
    pub server: Server,
    pub secrets: Vec<(String, String)>,
}

pub struct FormValues<'a> {
    pub name: &'a str,
    pub host: &'a str,
    pub user: &'a str,
    pub port: &'a str,
    pub auth: &'a str,
    pub credential: &'a str,
    pub passphrase: &'a str,
    pub group: &'a str,
}

pub fn build_server(v: &FormValues) -> Result<NewServer, String> {
    let port: u16 = if v.port.trim().is_empty() {
        22
    } else {
        v.port
            .trim()
            .parse()
            .map_err(|_| "port must be a number between 1 and 65535".to_string())?
    };
    let id = new_id();
    let mut secrets = Vec::new();
    let auth = match v.auth.trim().to_lowercase().as_str() {
        "" | "agent" => Auth::Agent,
        "key" => {
            if v.credential.trim().is_empty() {
                return Err("key auth needs the private key path".into());
            }
            let passphrase_secret = if v.passphrase.is_empty() {
                None
            } else {
                let sid = format!("key-{id}");
                secrets.push((sid.clone(), v.passphrase.to_string()));
                Some(sid)
            };
            Auth::Key {
                path: v.credential.trim().to_string(),
                passphrase_secret,
            }
        }
        "password" => {
            if v.credential.is_empty() {
                return Err("password auth needs a password".into());
            }
            let sid = format!("pw-{id}");
            secrets.push((sid.clone(), v.credential.to_string()));
            Auth::Password { secret: sid }
        }
        other => {
            return Err(format!(
                "unknown auth '{other}' (use agent, key or password)"
            ))
        }
    };
    let mut server = Server::new(v.name.trim(), v.host.trim(), v.user.trim(), auth);
    server.id = id;
    server.port = port;
    server.group = Some(v.group.trim().to_string()).filter(|g| !g.is_empty());
    server.validate().map_err(|e| e.to_string())?;
    Ok(NewServer { server, secrets })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(human_bytes(512.0), "512 B");
        assert_eq!(human_bytes(1536.0), "1.5 KB");
        assert_eq!(human_duration(59), "0m");
        assert_eq!(human_duration(3700), "1h 1m");
        assert_eq!(human_duration(90000), "1d 1h 0m");
    }

    #[test]
    fn rejects_path_traversal_names() {
        for bad in ["", ".", "..", "../x", "a/b", "a\\b", "C:evil"] {
            assert!(safe_local_name(bad).is_none(), "{bad}");
        }
        assert_eq!(safe_local_name("report.txt"), Some("report.txt"));
    }

    #[test]
    fn remote_paths() {
        assert_eq!(join_remote("/", "a"), "/a");
        assert_eq!(join_remote("/etc", "a"), "/etc/a");
        assert_eq!(parent_remote("/etc/nginx"), "/etc");
        assert_eq!(parent_remote("/etc"), "/");
        assert_eq!(parent_remote("/"), "/");
    }

    fn vals<'a>(auth: &'a str, cred: &'a str) -> FormValues<'a> {
        FormValues {
            name: "web",
            host: "h.example",
            user: "root",
            port: "",
            auth,
            credential: cred,
            passphrase: "",
            group: "",
        }
    }

    #[test]
    fn password_goes_to_vault_not_server() {
        let n = build_server(&vals("password", "s3cret")).unwrap();
        assert_eq!(n.secrets.len(), 1);
        let dump = format!("{:?}", n.server);
        assert!(!dump.contains("s3cret"));
        assert_eq!(n.server.port, 22);
    }

    #[test]
    fn form_errors() {
        assert!(build_server(&vals("key", "")).is_err());
        assert!(build_server(&vals("nope", "")).is_err());
        let mut v = vals("agent", "");
        v.port = "99999";
        assert!(build_server(&v).is_err());
        v.port = "22";
        v.host = "";
        assert!(build_server(&v).is_err());
    }
}
