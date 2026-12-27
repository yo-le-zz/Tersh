//! Servers, groups and workspaces. Contains no secret material: passwords and
//! passphrases live in the vault and are referenced by `secret_id`.

use crate::{paths, Error, Paths, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Auth {
    /// Private key file (optional passphrase stored in the vault).
    Key {
        path: String,
        #[serde(default)]
        passphrase_secret: Option<String>,
    },
    /// Password stored in the vault under `secret`.
    Password { secret: String },
    /// Keys offered by the running SSH agent.
    Agent,
    /// Key + OpenSSH certificate.
    Certificate {
        key_path: String,
        cert_path: String,
        #[serde(default)]
        passphrase_secret: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    pub user: String,
    pub auth: Auth,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default = "default_refresh")]
    pub refresh_secs: u64,
    #[serde(default = "default_timeout")]
    pub connect_timeout_secs: u64,
    #[serde(default)]
    pub auto_reconnect: bool,
    /// Name of the server to go through (ProxyJump).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jump: Option<String>,
}

fn default_port() -> u16 {
    22
}
fn default_refresh() -> u64 {
    5
}
fn default_timeout() -> u64 {
    10
}

impl Server {
    pub fn new(name: &str, host: &str, user: &str, auth: Auth) -> Self {
        Self {
            id: new_id(),
            name: name.to_string(),
            host: host.to_string(),
            port: 22,
            user: user.to_string(),
            auth,
            group: None,
            favorite: false,
            refresh_secs: default_refresh(),
            connect_timeout_secs: default_timeout(),
            auto_reconnect: false,
            jump: None,
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(Error::Invalid("server name is empty".into()));
        }
        if self.host.trim().is_empty()
            || self
                .host
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(Error::Invalid(format!("invalid host '{}'", self.host)));
        }
        if self.user.trim().is_empty()
            || self
                .user
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(Error::Invalid(format!("invalid user '{}'", self.user)));
        }
        if self.port == 0 {
            return Err(Error::Invalid("port must be between 1 and 65535".into()));
        }
        if !(1..=3600).contains(&self.refresh_secs) {
            return Err(Error::Invalid(
                "refresh must be between 1 and 3600 seconds".into(),
            ));
        }
        Ok(())
    }

    pub fn address(&self) -> String {
        format!("{}@{}:{}", self.user, self.host, self.port)
    }
}

pub fn new_id() -> String {
    let mut b = [0u8; 8];
    // A failing system RNG is not recoverable for id generation; fall back to time.
    if getrandom::fill(&mut b).is_err() {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        b = (t as u64).to_le_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Workspace {
    pub name: String,
    /// Server ids shown in this workspace.
    #[serde(default)]
    pub servers: Vec<String>,
    /// Screen restored when the workspace is selected (e.g. "dashboard").
    #[serde(default)]
    pub screen: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Inventory {
    #[serde(default)]
    pub groups: Vec<String>,
    #[serde(default)]
    pub servers: Vec<Server>,
    #[serde(default)]
    pub workspaces: Vec<Workspace>,
}

impl Inventory {
    /// The servers to go through to reach `server`, first hop first.
    pub fn jump_chain(&self, server: &Server) -> Result<Vec<Server>> {
        let mut chain = Vec::new();
        let mut seen = vec![server.name.clone()];
        let mut next = server.jump.clone();
        while let Some(name) = next {
            if seen.contains(&name) {
                return Err(Error::Invalid(format!("jump hosts loop at '{name}'")));
            }
            if chain.len() >= 4 {
                return Err(Error::Invalid("more than 4 jump hosts".into()));
            }
            let hop = self
                .servers
                .iter()
                .find(|s| s.name == name)
                .ok_or_else(|| Error::Invalid(format!("unknown jump host '{name}'")))?;
            seen.push(name);
            next = hop.jump.clone();
            chain.push(hop.clone());
        }
        chain.reverse();
        Ok(chain)
    }

    pub fn load(paths: &Paths) -> Result<Self> {
        let f = paths.servers_file();
        match std::fs::read_to_string(&f) {
            Ok(s) => toml::from_str(&s).map_err(|e| Error::Config {
                path: f,
                message: e.to_string(),
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(Error::io(f, e)),
        }
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        paths.ensure()?;
        let f = paths.servers_file();
        let s = toml::to_string_pretty(self).map_err(|e| Error::Config {
            path: f.clone(),
            message: e.to_string(),
        })?;
        paths::write_private(&f, s.as_bytes())
    }

    pub fn add(&mut self, server: Server) -> Result<()> {
        server.validate()?;
        if self.servers.iter().any(|s| s.name == server.name) {
            return Err(Error::Invalid(format!(
                "a server named '{}' already exists",
                server.name
            )));
        }
        if let Some(g) = &server.group {
            if !self.groups.contains(g) {
                self.groups.push(g.clone());
            }
        }
        self.servers.push(server);
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let n = self.servers.len();
        self.servers.retain(|s| s.id != id);
        for w in &mut self.workspaces {
            w.servers.retain(|x| x != id);
        }
        self.servers.len() != n
    }

    pub fn get(&self, id: &str) -> Option<&Server> {
        self.servers.iter().find(|s| s.id == id)
    }

    /// Case-insensitive search on name, host, user and group.
    pub fn search(&self, q: &str) -> Vec<&Server> {
        let q = q.to_lowercase();
        self.servers
            .iter()
            .filter(|s| {
                q.is_empty()
                    || s.name.to_lowercase().contains(&q)
                    || s.host.to_lowercase().contains(&q)
                    || s.user.to_lowercase().contains(&q)
                    || s.group.as_deref().unwrap_or("").to_lowercase().contains(&q)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn srv(name: &str) -> Server {
        Server::new(name, "example.org", "root", Auth::Agent)
    }

    #[test]
    fn rejects_duplicates_and_bad_hosts() {
        let mut inv = Inventory::default();
        inv.add(srv("a")).unwrap();
        assert!(inv.add(srv("a")).is_err());
        let mut bad = srv("b");
        bad.host = "bad host".into();
        assert!(inv.add(bad).is_err());
    }

    #[test]
    fn roundtrip_and_search() {
        let dir = tempfile::tempdir().unwrap();
        let p = Paths::under(dir.path());
        let mut inv = Inventory::default();
        let mut s = srv("web");
        s.group = Some("prod".into());
        inv.add(s).unwrap();
        inv.save(&p).unwrap();
        let back = Inventory::load(&p).unwrap();
        assert_eq!(back.servers.len(), 1);
        assert_eq!(back.groups, vec!["prod".to_string()]);
        assert_eq!(back.search("PROD").len(), 1);
        assert!(back.search("zzz").is_empty());
    }
}

#[cfg(test)]
mod jump_tests {
    use super::*;

    #[test]
    fn chains_are_ordered_and_loops_refused() {
        let make = |n: &str, j: Option<&str>| {
            let mut s = Server::new(n, "h", "u", Auth::Agent);
            s.jump = j.map(String::from);
            s
        };
        let mut inv = Inventory {
            servers: vec![make("a", None), make("b", Some("a")), make("c", Some("b"))],
            ..Default::default()
        };
        let names: Vec<String> = inv
            .jump_chain(&inv.servers[2])
            .unwrap()
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert_eq!(names, ["a", "b"]);
        inv.servers[0].jump = Some("c".into());
        assert!(inv.jump_chain(&inv.servers[2]).is_err());
    }
}
