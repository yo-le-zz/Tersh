//! Optional remote agent: protocol, unit file and lifecycle commands.
//!
//! The agent samples metrics every few seconds on the server and keeps a
//! persistent history. Tersh talks to it over the existing SSH connection by
//! running `tersh-agent query`: no extra port, no extra authentication.

use crate::metrics::Snapshot;
use serde::{Deserialize, Serialize};

pub const BIN_PATH: &str = "/usr/local/bin/tersh-agent";
pub const UNIT_PATH: &str = "/etc/systemd/system/tersh-agent.service";
pub const PROTOCOL: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub t: u64,
    pub snap: Snapshot,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub version: String,
    pub protocol: u32,
    pub samples: usize,
    pub interval_secs: u64,
}

pub fn unit_file() -> String {
    format!("[Unit]\nDescription=Tersh agent (metrics history)\nAfter=network.target\n\n[Service]\nExecStart={BIN_PATH} run\nRestart=on-failure\nDynamicUser=yes\nStateDirectory=tersh-agent\nProtectSystem=strict\nProtectHome=yes\nNoNewPrivileges=yes\n\n[Install]\nWantedBy=multi-user.target\n")
}

/// Directory used by the agent for its state, depending on how it runs.
pub const STATE_DIR_SYSTEM: &str = "/var/lib/tersh-agent";

pub fn parse_samples(out: &str) -> Vec<Sample> {
    out.lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// Remote commands to manage the agent. `sudo` is "" for root or "sudo -n ".
pub fn cmd_status() -> String {
    format!("{BIN_PATH} status 2>&1")
}
pub fn cmd_query(n: usize) -> String {
    format!("{BIN_PATH} query {n} 2>/dev/null")
}
pub fn cmd_start(sudo: &str) -> String {
    format!("{sudo}systemctl start tersh-agent 2>&1")
}
pub fn cmd_stop(sudo: &str) -> String {
    format!("{sudo}systemctl stop tersh-agent 2>&1")
}
pub fn cmd_restart(sudo: &str) -> String {
    format!("{sudo}systemctl restart tersh-agent 2>&1")
}
pub fn cmd_is_active() -> String {
    "systemctl is-active tersh-agent 2>&1".into()
}
pub fn cmd_uninstall(sudo: &str) -> String {
    format!("{sudo}systemctl disable --now tersh-agent 2>&1; {sudo}rm -f {UNIT_PATH} {BIN_PATH}; {sudo}systemctl daemon-reload 2>&1; echo uninstalled")
}
pub fn cmd_enable(sudo: &str) -> String {
    format!("{sudo}systemctl daemon-reload && {sudo}systemctl enable --now tersh-agent 2>&1")
}

/// Maps `uname -m` to the agent artifact architecture.
pub fn arch_of(uname_m: &str) -> Option<&'static str> {
    match uname_m.trim() {
        "x86_64" | "amd64" => Some("amd64"),
        "aarch64" | "arm64" => Some("arm64"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_is_hardened() {
        let u = unit_file();
        assert!(
            u.contains("ExecStart=/usr/local/bin/tersh-agent run")
                && u.contains("NoNewPrivileges=yes")
                && u.contains("DynamicUser=yes")
        );
    }

    #[test]
    fn samples_roundtrip_and_garbage_is_skipped() {
        let s = Sample {
            t: 5,
            snap: Snapshot {
                processes: Some(3),
                ..Default::default()
            },
        };
        let text = format!(
            "{}\nnot json\n{}\n",
            serde_json::to_string(&s).unwrap(),
            serde_json::to_string(&s).unwrap()
        );
        assert_eq!(parse_samples(&text).len(), 2);
    }

    #[test]
    fn arch_mapping() {
        assert_eq!(arch_of("x86_64\n"), Some("amd64"));
        assert_eq!(arch_of("aarch64"), Some("arm64"));
        assert_eq!(arch_of("riscv64"), None);
    }
}
