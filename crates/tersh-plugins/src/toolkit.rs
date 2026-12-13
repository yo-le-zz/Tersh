//! Admin toolkit: ready-made read-only commands for the Admin shell (Ctrl+T).

use crate::common::{register, StaticUi};
use crate::sdk;
use std::time::Duration;

const TOOLS: &[(&str, &str, &str)] = &[
    ("disk", "Disk usage", "df -hP"),
    ("inodes", "Inode usage", "df -iP"),
    ("mem", "Memory", "free -h"),
    ("swap", "Swap in use", "swapon --show 2>&1"),
    ("uptime", "Uptime and load", "uptime"),
    ("who", "Logged-in users", "who -a"),
    ("last", "Last logins", "last -n 15 2>&1"),
    (
        "topcpu",
        "Top CPU processes",
        "ps -eo pid,user,pcpu,pmem,comm --sort=-pcpu | head -n 15",
    ),
    (
        "topmem",
        "Top memory processes",
        "ps -eo pid,user,pcpu,pmem,comm --sort=-pmem | head -n 15",
    ),
    (
        "ports",
        "Listening ports",
        "ss -ltnp 2>&1 || netstat -ltnp 2>&1",
    ),
    ("conns", "Connection summary", "ss -s"),
    ("route", "Routing table", "ip route"),
    ("dns", "DNS configuration", "cat /etc/resolv.conf"),
    ("hosts", "Hosts file", "cat /etc/hosts"),
    ("os", "OS release", "cat /etc/os-release"),
    ("kernel", "Kernel version", "uname -a"),
    ("failed", "Failed services", "systemctl --failed --no-pager"),
    (
        "journal",
        "Journal errors",
        "journalctl -p err -n 40 --no-pager",
    ),
    ("docker", "Docker containers", "docker ps -a"),
    ("cron", "User crontab", "crontab -l 2>&1"),
    ("mounts", "Mounted filesystems", "findmnt 2>&1 || mount"),
    ("lsblk", "Block devices", "lsblk"),
];

pub fn ui() -> StaticUi {
    StaticUi {
        admin_tools: TOOLS
            .iter()
            .map(|(n, t, c)| (n.to_string(), t.to_string(), c.to_string()))
            .collect(),
        ..Default::default()
    }
}

pub fn run() -> Result<(), String> {
    let mut h = sdk::connect("admin-toolkit")?;
    register(&mut h, &ui())?;
    // Nothing else to do: keep the process alive so the tools stay registered.
    loop {
        h.next_event(Duration::from_secs(3600))?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_are_read_only() {
        for (name, _, cmd) in TOOLS {
            assert!(!tersh_core::admin::is_dangerous(cmd), "{name}");
        }
    }
}
