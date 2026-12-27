//! Import of an existing OpenSSH client configuration (`~/.ssh/config`).
//! Wildcard hosts are skipped; unsupported directives are ignored.

use crate::model::{Auth, Server};

#[derive(Debug, Default, Clone)]
struct Block {
    alias: String,
    hostname: Option<String>,
    user: Option<String>,
    port: Option<u16>,
    identity: Option<String>,
    jump: Option<String>,
}

pub fn parse(text: &str, default_user: &str) -> Vec<Server> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut cur: Option<Block> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (kw, val) = match line.split_once(|c: char| c.is_whitespace() || c == '=') {
            Some((k, v)) => (
                k.to_lowercase(),
                v.trim().trim_start_matches('=').trim().trim_matches('"'),
            ),
            None => continue,
        };
        match kw.as_str() {
            "host" => {
                if let Some(b) = cur.take() {
                    blocks.push(b);
                }
                // Only the first concrete alias of a Host line is imported.
                let alias = val
                    .split_whitespace()
                    .find(|a| !a.contains(['*', '?', '!']));
                cur = alias.map(|a| Block {
                    alias: a.to_string(),
                    ..Block::default()
                });
            }
            "hostname" => {
                if let Some(b) = cur.as_mut() {
                    b.hostname = Some(val.to_string())
                }
            }
            "user" => {
                if let Some(b) = cur.as_mut() {
                    b.user = Some(val.to_string())
                }
            }
            "port" => {
                if let Some(b) = cur.as_mut() {
                    b.port = val.parse().ok()
                }
            }
            "proxyjump" => {
                if let Some(b) = cur.as_mut() {
                    // Only aliases of the same file can be followed.
                    let last = val.split(',').next_back().unwrap_or("").trim();
                    if last != "none" && !last.contains(['@', ':']) && !last.is_empty() {
                        b.jump.get_or_insert(last.to_string());
                    }
                }
            }
            "identityfile" => {
                if let Some(b) = cur.as_mut() {
                    b.identity.get_or_insert(val.to_string());
                }
            }
            _ => {}
        }
    }
    if let Some(b) = cur {
        blocks.push(b);
    }

    blocks
        .into_iter()
        .map(|b| {
            let auth = match b.identity {
                Some(path) => Auth::Key {
                    path,
                    passphrase_secret: None,
                },
                None => Auth::Agent,
            };
            let mut s = Server::new(
                &b.alias,
                b.hostname.as_deref().unwrap_or(&b.alias),
                b.user.as_deref().unwrap_or(default_user),
                auth,
            );
            if let Some(p) = b.port {
                s.port = p;
            }
            s.group = Some("ssh_config".into());
            s.jump = b.jump;
            s
        })
        .filter(|s| s.validate().is_ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_concrete_hosts_only() {
        let cfg = "Host *\n  User nobody\n\nHost web db\n  HostName 10.0.0.5\n  User deploy\n  Port 2200\n  IdentityFile ~/.ssh/id_ed25519\n\nHost bare\n";
        let v = parse(cfg, "me");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].name, "web");
        assert_eq!(v[0].host, "10.0.0.5");
        assert_eq!(v[0].port, 2200);
        assert!(matches!(v[0].auth, Auth::Key { .. }));
        assert_eq!(v[1].host, "bare");
        assert_eq!(v[1].user, "me");
        assert_eq!(v[1].auth, Auth::Agent);
    }
}
