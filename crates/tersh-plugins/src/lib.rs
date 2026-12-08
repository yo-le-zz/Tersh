//! Built-in Tersh plugins. They run inside the Tersh executable
//! (`tersh --plugin <id>`) as separate processes speaking the plugin protocol,
//! exactly like third-party plugins, and need the same permissions.

mod common;
mod export;
mod fleet;
mod journal;
mod reports;
pub mod sdk;
mod security;
mod sftp_tools;
mod themes;
mod toolkit;

use std::path::Path;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct Bundled {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub permissions: &'static [&'static str],
    pub run: fn() -> Result<(), String>,
}

pub const BUNDLED: &[Bundled] = &[
    Bundled { id: "fleet-summary", name: "Fleet summary", description: "Dashboard panel and view: connected servers, average CPU and RAM, busiest server.", permissions: &["ui", "servers_read", "metrics"], run: fleet::run },
    Bundled { id: "metrics-export", name: "Metrics export", description: "Exports the current metrics of every connected server to a CSV file.", permissions: &["ui", "servers_read", "metrics"], run: export::run },
    Bundled { id: "session-journal", name: "Session journal", description: "Records connections, disconnections and alerts of the session.", permissions: &["ui", "events"], run: journal::run },
    Bundled { id: "theme-rotator", name: "Theme rotator", description: "Palette commands: next, previous and random theme.", permissions: &["ui"], run: themes::rotator },
    Bundled { id: "theme-by-time", name: "Day/night theme", description: "Switches between a day and a night theme automatically (off until you enable it).", permissions: &["ui"], run: themes::by_time },
    Bundled { id: "admin-toolkit", name: "Admin toolkit", description: "22 ready-made read-only commands for the Admin shell (Ctrl+T).", permissions: &["ui"], run: toolkit::run },
    Bundled { id: "security-audit", name: "Security audit", description: "Read-only audit of the active server: SSH settings, UID 0 accounts, open ports, pending restart.", permissions: &["ui", "ssh_exec"], run: security::run },
    Bundled { id: "log-inspector", name: "Log inspector", description: "Recent errors, authentication failures, kernel and boot messages.", permissions: &["ui", "ssh_exec"], run: reports::log_inspector },
    Bundled { id: "service-doctor", name: "Service doctor", description: "Failed and running services, timers, slowest services at boot.", permissions: &["ui", "ssh_exec"], run: reports::service_doctor },
    Bundled { id: "process-doctor", name: "Process doctor", description: "Top CPU and memory processes, zombies, load and limits.", permissions: &["ui", "ssh_exec"], run: reports::process_doctor },
    Bundled { id: "docker-overview", name: "Docker overview", description: "Containers, resource usage, disk usage and images.", permissions: &["ui", "ssh_exec"], run: reports::docker_overview },
    Bundled { id: "disk-hogs", name: "Disk hogs", description: "Largest directories and files, filesystems and inode usage.", permissions: &["ui", "ssh_exec"], run: reports::disk_hogs },
    Bundled { id: "net-diagnostics", name: "Network diagnostics", description: "Connectivity check, listening ports, interfaces and connection summary.", permissions: &["ui", "ssh_exec"], run: reports::net_diagnostics },
    Bundled { id: "updates-check", name: "Updates check", description: "Pending package updates (apt, dnf, pacman, apk) and restart flag.", permissions: &["ui", "ssh_exec"], run: reports::updates_check },
    Bundled { id: "cert-watch", name: "Certificate watch", description: "Let's Encrypt certificate expiry and SSH host key fingerprints.", permissions: &["ui", "ssh_exec"], run: reports::cert_watch },
    Bundled { id: "hardware-report", name: "Hardware report", description: "CPU, memory, disks, PCI/USB devices and temperatures.", permissions: &["ui", "ssh_exec"], run: reports::hardware_report },
    Bundled { id: "sftp-tools", name: "SFTP tools", description: "SFTP explorer actions: checksum, stat, preview, tail, word count, type, size.", permissions: &["ui", "ssh_exec"], run: sftp_tools::run },
];

pub fn find(id: &str) -> Option<&'static Bundled> {
    BUNDLED.iter().find(|b| b.id == id)
}

/// The `plugin.toml` of a built-in plugin.
pub fn manifest_toml(b: &Bundled) -> String {
    let perms = b
        .permissions
        .iter()
        .map(|p| format!("\"{p}\""))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "id = \"{id}\"\nname = \"{name}\"\nversion = \"{VERSION}\"\nauthor = \"yolezz\"\ndescription = \"{desc}\"\napi = \">=1.0.0,<2.0.0\"\nentry = \"@self\"\nargs = [\"--plugin\", \"{id}\"]\npermissions = [{perms}]\n",
        id = b.id,
        name = b.name,
        desc = b.description.replace('"', "\\\"")
    )
}

/// Writes (or refreshes) the manifests of the built-in plugins. They stay
/// disabled until the user enables them.
pub fn install_bundled(plugins_dir: &Path) -> std::io::Result<()> {
    for b in BUNDLED {
        let dir = plugins_dir.join(b.id);
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("plugin.toml");
        let want = manifest_toml(b);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(want.as_str()) {
            std::fs::write(&path, want)?;
        }
    }
    Ok(())
}

/// Entry point of `tersh --plugin <id>`: returns the process exit code.
pub fn run(id: &str) -> i32 {
    match find(id) {
        None => {
            eprintln!("unknown built-in plugin '{id}'");
            2
        }
        Some(b) => match sdk::finish((b.run)()) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{id}: {e}");
                1
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tersh_core::plugin::Manifest;

    #[test]
    fn every_manifest_is_valid_and_ids_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for b in BUNDLED {
            assert!(seen.insert(b.id), "duplicate {}", b.id);
            let m =
                Manifest::from_toml(&manifest_toml(b)).unwrap_or_else(|e| panic!("{}: {e}", b.id));
            m.check_api().unwrap();
            assert_eq!(m.permissions.len(), b.permissions.len(), "{}", b.id);
        }
        assert!(BUNDLED.len() >= 15);
    }

    #[test]
    fn install_is_idempotent_and_refreshes() {
        let d = tempfile::tempdir().unwrap();
        install_bundled(d.path()).unwrap();
        let f = d.path().join("fleet-summary/plugin.toml");
        std::fs::write(&f, "old").unwrap();
        install_bundled(d.path()).unwrap();
        assert!(std::fs::read_to_string(&f)
            .unwrap()
            .contains("fleet-summary"));
    }
}
