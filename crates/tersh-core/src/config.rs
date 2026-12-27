//! Application settings (no secrets). Everything is editable from the UI.

use crate::{paths, Error, Paths, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A port forward saved for a server.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Tunnel {
    pub server: String,
    /// Local port, on 127.0.0.1 only.
    pub listen: u16,
    /// `host:port` as seen by the server; empty for a SOCKS proxy.
    #[serde(default)]
    pub target: String,
    /// Opened as soon as the server is connected.
    #[serde(default)]
    pub auto: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "d_theme")]
    pub theme: String,
    #[serde(default = "d_true")]
    pub mouse: bool,
    #[serde(default = "d_true")]
    pub notifications: bool,
    #[serde(default)]
    pub system_notifications: bool,
    #[serde(default = "d_history")]
    pub graph_history_points: usize,
    #[serde(default = "d_repo")]
    pub repositories: Vec<RepoSource>,
    /// action name -> key (e.g. "quit" -> "ctrl+q").
    #[serde(default)]
    pub keybindings: BTreeMap<String, String>,
    /// "plugin/action" -> key chosen by the user.
    #[serde(default)]
    pub plugin_keys: BTreeMap<String, String>,
    /// Where alerts are sent.
    #[serde(default)]
    pub webhooks: Vec<crate::alerts::Webhook>,
    #[serde(default)]
    pub tasks: Vec<crate::runbook::Task>,
    #[serde(default)]
    pub tunnels: Vec<Tunnel>,
    /// Patterns never synchronised (`*.log`, `node_modules/`).
    #[serde(default)]
    pub sync_excludes: Vec<String>,
    /// Transfer speed limit in KiB/s (0: none).
    #[serde(default)]
    pub rate_limit_kib: u64,
    #[serde(default = "d_true")]
    pub first_run: bool,
    /// Remember the vault passphrase in the OS keystore.
    #[serde(default)]
    pub keystore: bool,
    /// Protect the vault passphrase with the TPM when one is usable.
    #[serde(default)]
    pub tpm: bool,
    #[serde(default = "d_alerts")]
    pub alerts: Vec<crate::alerts::AlertRule>,
    #[serde(default)]
    pub active_workspace: Option<String>,
    /// Width of the list pane in the Servers screen (percent).
    #[serde(default = "d_split")]
    pub list_split_pct: u16,
    /// Folder holding `tersh-agent-linux-<arch>` binaries for agent installation.
    #[serde(default)]
    pub agent_dir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoSource {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub official: bool,
}

pub const OFFICIAL_REPO_URL: &str =
    "https://raw.githubusercontent.com/yo-le-zz/Tersh/main/repository/index.json";

fn d_theme() -> String {
    "tersh-dark".into()
}
fn d_true() -> bool {
    true
}
fn d_history() -> usize {
    120
}
fn d_split() -> u16 {
    60
}
fn d_alerts() -> Vec<crate::alerts::AlertRule> {
    use crate::alerts::{AlertRule, Metric};
    vec![
        AlertRule {
            metric: Metric::Cpu,
            threshold: 90.0,
            for_secs: 0,
            group: None,
            critical: false,
        },
        AlertRule {
            metric: Metric::Memory,
            threshold: 90.0,
            for_secs: 0,
            group: None,
            critical: false,
        },
        AlertRule {
            metric: Metric::Disk,
            threshold: 90.0,
            for_secs: 0,
            group: None,
            critical: false,
        },
        AlertRule {
            metric: Metric::Temperature,
            threshold: 85.0,
            for_secs: 0,
            group: None,
            critical: false,
        },
    ]
}
fn d_repo() -> Vec<RepoSource> {
    vec![RepoSource {
        name: "Tersh (official)".into(),
        url: OFFICIAL_REPO_URL.into(),
        official: true,
    }]
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: d_theme(),
            mouse: true,
            notifications: true,
            system_notifications: false,
            graph_history_points: d_history(),
            repositories: d_repo(),
            keybindings: BTreeMap::new(),
            plugin_keys: BTreeMap::new(),
            webhooks: Vec::new(),
            tasks: Vec::new(),
            tunnels: Vec::new(),
            sync_excludes: Vec::new(),
            rate_limit_kib: 0,
            first_run: true,
            keystore: false,
            tpm: false,
            alerts: d_alerts(),
            active_workspace: None,
            list_split_pct: d_split(),
            agent_dir: None,
        }
    }
}

impl Config {
    pub fn load(paths: &Paths) -> Result<Self> {
        let f = paths.config_file();
        match std::fs::read_to_string(&f) {
            Ok(s) => {
                let mut c: Config = toml::from_str(&s).map_err(|e| Error::Config {
                    path: f,
                    message: e.to_string(),
                })?;
                c.sanitize();
                Ok(c)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(Error::io(f, e)),
        }
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        paths.ensure()?;
        let f = paths.config_file();
        let s = toml::to_string_pretty(self).map_err(|e| Error::Config {
            path: f.clone(),
            message: e.to_string(),
        })?;
        paths::write_private(&f, s.as_bytes())
    }

    /// Only the repository flagged official by Tersh itself is trusted; a
    /// config file cannot promote another source.
    fn sanitize(&mut self) {
        self.graph_history_points = self.graph_history_points.clamp(10, 3600);
        self.list_split_pct = self.list_split_pct.clamp(20, 80);
        for r in &mut self.repositories {
            r.official = r.url == OFFICIAL_REPO_URL;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_when_missing() {
        let d = tempfile::tempdir().unwrap();
        let c = Config::load(&Paths::under(d.path())).unwrap();
        assert!(c.first_run && c.mouse);
        assert!(c.repositories[0].official);
    }

    #[test]
    fn config_cannot_forge_official_flag() {
        let d = tempfile::tempdir().unwrap();
        let p = Paths::under(d.path());
        p.ensure().unwrap();
        std::fs::write(
            p.config_file(),
            "[[repositories]]\nname='x'\nurl='https://evil.example/index.json'\nofficial=true\n",
        )
        .unwrap();
        let c = Config::load(&p).unwrap();
        assert!(!c.repositories[0].official);
    }

    #[test]
    fn invalid_toml_reports_path() {
        let d = tempfile::tempdir().unwrap();
        let p = Paths::under(d.path());
        p.ensure().unwrap();
        std::fs::write(p.config_file(), "theme = [").unwrap();
        assert!(matches!(Config::load(&p), Err(Error::Config { .. })));
    }
}
