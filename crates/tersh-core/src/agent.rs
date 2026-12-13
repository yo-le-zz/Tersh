//! Optional remote agent: protocol, unit file and lifecycle commands.
//!
//! The agent samples metrics every few seconds on the server and keeps a
//! persistent history. Tersh talks to it over the existing SSH connection by
//! running `tersh-agent query`: no extra port, no extra authentication.

use crate::metrics::Snapshot;
use serde::{Deserialize, Serialize};

pub const BIN_PATH: &str = "/usr/local/bin/tersh-agent";
pub const UNIT_PATH: &str = "/etc/systemd/system/tersh-agent.service";
pub const PROTOCOL: u32 = 2;
pub const INSTALL_URL: &str =
    "https://raw.githubusercontent.com/yo-le-zz/Tersh/main/scripts/install-agent.sh";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub t: u64,
    pub snap: Snapshot,
    /// Detailed statistics only an agent can provide (per core, per process...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<Extended>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DiskInfo {
    pub mount: String,
    pub used_pct: f64,
    pub total_kb: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NetInfo {
    pub iface: String,
    pub rx_s: f64,
    pub tx_s: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GpuInfo {
    pub util_pct: f64,
    pub mem_used_mb: f64,
    pub mem_total_mb: f64,
    pub temp_c: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProcInfo {
    pub pid: u32,
    pub name: String,
    pub cpu_pct: f64,
    pub mem_pct: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Extended {
    pub cores: Vec<f64>,
    pub mem_total_kb: u64,
    pub mem_used_kb: u64,
    pub mem_cached_kb: u64,
    pub swap_total_kb: u64,
    pub swap_used_kb: u64,
    pub disks: Vec<DiskInfo>,
    pub nets: Vec<NetInfo>,
    pub temps: Vec<(String, f64)>,
    pub gpu: Option<GpuInfo>,
    pub procs: Vec<ProcInfo>,
    pub procs_total: u32,
    pub containers: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub version: String,
    pub protocol: u32,
    pub samples: usize,
    pub interval_secs: u64,
}

pub fn unit_file() -> String {
    unit_file_with(false)
}

/// `discoverable` makes the agent answer LAN discovery probes (UDP 47474).
pub fn unit_file_with(discoverable: bool) -> String {
    let flag = if discoverable { " --discoverable" } else { "" };
    format!("[Unit]\nDescription=Tersh agent (metrics history)\nAfter=network.target\n\n[Service]\nExecStart={BIN_PATH} run{flag}\nRestart=on-failure\nDynamicUser=yes\nStateDirectory=tersh-agent\nProtectSystem=strict\nProtectHome=yes\nNoNewPrivileges=yes\n\n[Install]\nWantedBy=multi-user.target\n")
}

/// Unit file shipped inside the .deb and .rpm packages (binary in /usr/bin, options in /etc/tersh-agent.conf).
pub fn package_unit_file() -> String {
    "[Unit]\nDescription=Tersh agent (metrics history)\nDocumentation=https://github.com/yo-le-zz/Tersh\nAfter=network.target\n\n[Service]\nEnvironmentFile=-/etc/tersh-agent.conf\nExecStart=/usr/bin/tersh-agent run $TERSH_AGENT_ARGS\nRestart=on-failure\nDynamicUser=yes\nStateDirectory=tersh-agent\nProtectSystem=strict\nProtectHome=yes\nNoNewPrivileges=yes\n\n[Install]\nWantedBy=multi-user.target\n".to_string()
}

/// Directory used by the agent for its state, depending on how it runs.
pub const STATE_DIR_SYSTEM: &str = "/var/lib/tersh-agent";

pub fn parse_samples(out: &str) -> Vec<Sample> {
    out.lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// Remote commands to manage the agent. `sudo` is "" for root or "sudo -n ".
/// The agent binary wherever it was installed (package: /usr/bin, script: /usr/local/bin).
const BIN: &str = "$(command -v tersh-agent 2>/dev/null || echo /usr/local/bin/tersh-agent)";

pub fn cmd_status() -> String {
    format!("{BIN} status 2>&1")
}
pub fn cmd_query(n: usize) -> String {
    format!("{BIN} query {n} 2>/dev/null")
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
    format!("{sudo}{BIN} uninstall 2>&1")
}
/// One command that downloads and installs the agent on the server it runs on.
pub fn cmd_install_oneliner(sudo: &str) -> String {
    cmd_install_oneliner_with(sudo, "")
}

/// Same, with extra installer arguments such as `--discoverable`.
pub fn cmd_install_oneliner_with(sudo: &str, args: &str) -> String {
    format!(
        "{{ curl -fsSL {INSTALL_URL} || wget -qO- {INSTALL_URL}; }} > /tmp/tersh-install-agent.sh && {sudo}sh /tmp/tersh-install-agent.sh {args} 2>&1; rm -f /tmp/tersh-install-agent.sh"
    )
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
            ext: None,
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
