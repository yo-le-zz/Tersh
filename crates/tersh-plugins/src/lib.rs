//! Built-in Tersh plugins. They run inside the Tersh executable
//! (`tersh --plugin <id>`) as separate processes speaking the plugin protocol,
//! exactly like third-party plugins, and need the same permissions.
//!
//! "Lazy" plugins only register commands, tools or actions: Tersh knows them
//! from `static_ui` and starts the process the first time one is used, so an
//! idle Tersh does not keep dozens of processes alive.

mod ai;
mod common;
mod export;
mod fleet;
mod forge;
mod journal;
mod more;
mod reports;
pub mod sdk;
mod security;
mod sftp_tools;
mod themes;
mod toolkit;

pub use common::StaticUi;
use std::path::Path;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct Bundled {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// Extra requirement or tip shown in the usage text.
    pub hint: &'static str,
    pub permissions: &'static [&'static str],
    pub lazy: bool,
    pub ui: fn() -> StaticUi,
    pub run: fn() -> Result<(), String>,
}

fn no_ui() -> StaticUi {
    StaticUi::default()
}

macro_rules! b {
    ($id:literal, $name:literal, $desc:literal, $hint:literal, [$($p:literal),*], lazy $ui:expr, $run:expr) => {
        Bundled { id: $id, name: $name, description: $desc, hint: $hint, permissions: &[$($p),*], lazy: true, ui: $ui, run: $run }
    };
    ($id:literal, $name:literal, $desc:literal, $hint:literal, [$($p:literal),*], eager $run:expr) => {
        Bundled { id: $id, name: $name, description: $desc, hint: $hint, permissions: &[$($p),*], lazy: false, ui: no_ui, run: $run }
    };
}

pub const BUNDLED: &[Bundled] = &[
    b!("fleet-summary", "Fleet summary", "Dashboard panel and view: connected servers, average CPU and RAM, busiest server.", "Look at the bottom of the Dashboard (F2) for the panel, and at this plugin's details for the graph.", ["ui", "servers_read", "metrics"], eager fleet::run),
    b!("session-journal", "Session journal", "Records connections, disconnections and alerts of the session.", "Run 'Show the session journal' from the palette to read it.", ["ui", "events"], eager journal::run),
    b!("theme-by-time", "Day/night theme", "Switches between a day and a night theme automatically (off until you enable it).", "Run 'Toggle automatic day/night theme' from the palette. Day is 07:00 to 19:00 local time.", ["ui"], eager themes::by_time),
    b!("metrics-export", "Metrics export", "Exports the current metrics of every connected server to a CSV file.", "The file is written in your home folder; its name is shown in a notification.", ["ui", "servers_read", "metrics"], lazy export::ui, export::run),
    b!("theme-rotator", "Theme rotator", "Palette commands: next, previous and random theme.", "", ["ui"], lazy themes::rotator_ui, themes::rotator),
    b!("theme-forge", "Theme forge", "Creates a complete theme from one accent color, with a live preview of the whole interface.", "Type a color like #ff8800, choose dark or light, watch the interface change, press n for another variation, or type a name to save. The full editor is in the Themes screen (F7, key n).", ["ui", "themes"], lazy forge::ui, forge::run),
    b!("admin-toolkit", "Admin toolkit", "22 ready-made read-only commands for the Admin shell.", "", ["ui"], lazy toolkit::ui, toolkit::run),
    b!("security-audit", "Security audit", "Read-only audit of the active server: SSH settings, UID 0 accounts, open ports, pending restart.", "The report starts with a FINDINGS list: lines with a warning sign deserve attention.", ["ui", "ssh_exec"], lazy security::ui, security::run),
    b!("log-inspector", "Log inspector", "Recent errors, authentication failures, kernel and boot messages.", "Some logs need read permission: an empty result can mean 'not allowed' rather than 'nothing found'.", ["ui", "ssh_exec"], lazy reports::log_inspector_ui, reports::log_inspector),
    b!("service-doctor", "Service doctor", "Failed and running services, timers, slowest services at boot.", "Needs systemd on the server.", ["ui", "ssh_exec"], lazy reports::service_doctor_ui, reports::service_doctor),
    b!("process-doctor", "Process doctor", "Top CPU and memory processes, zombies, load and limits.", "", ["ui", "ssh_exec"], lazy reports::process_doctor_ui, reports::process_doctor),
    b!("memory-doctor", "Memory doctor", "Memory and swap, largest processes, out-of-memory events.", "", ["ui", "ssh_exec"], lazy reports::memory_doctor_ui, reports::memory_doctor),
    b!("docker-overview", "Docker overview", "Containers, resource usage, disk usage and images.", "Needs Docker on the server, and an account allowed to run `docker` (root or member of the docker group). Without that, the window shows Docker's own error message. For start/stop/restart use Admin (F5) > Docker.", ["ui", "ssh_exec"], lazy reports::docker_overview_ui, reports::docker_overview),
    b!("disk-hogs", "Disk hogs", "Largest directories and files, filesystems and inode usage.", "The file search is limited to 25 seconds.", ["ui", "ssh_exec"], lazy reports::disk_hogs_ui, reports::disk_hogs),
    b!("net-diagnostics", "Network diagnostics", "Connectivity check, listening ports, interfaces and connection summary.", "", ["ui", "ssh_exec"], lazy reports::net_diagnostics_ui, reports::net_diagnostics),
    b!("updates-check", "Updates check", "Pending package updates (apt, dnf, pacman, apk) and restart flag.", "It only lists updates, it never installs anything.", ["ui", "ssh_exec"], lazy reports::updates_check_ui, reports::updates_check),
    b!("cert-watch", "Certificate watch", "Let's Encrypt certificate expiry and SSH host key fingerprints.", "Reading /etc/letsencrypt usually needs root: unreadable certificates are reported as such.", ["ui", "ssh_exec"], lazy reports::cert_watch_ui, reports::cert_watch),
    b!("hardware-report", "Hardware report", "CPU, memory, disks, PCI/USB devices and temperatures.", "", ["ui", "ssh_exec"], lazy reports::hardware_report_ui, reports::hardware_report),
    b!("user-audit", "User audit", "Accounts that can log in, administrator groups, last logins, current sessions.", "", ["ui", "ssh_exec"], lazy reports::user_audit_ui, reports::user_audit),
    b!("keys-audit", "SSH keys audit", "Fingerprints of the authorized SSH keys found on the server.", "Only files your account can read are listed.", ["ui", "ssh_exec"], lazy reports::keys_audit_ui, reports::keys_audit),
    b!("time-sync", "Time sync", "Time synchronization status (timedatectl, chrony, ntp).", "", ["ui", "ssh_exec"], lazy reports::time_sync_ui, reports::time_sync),
    b!("sftp-tools", "SFTP tools", "SFTP explorer actions: checksum, stat, preview, tail, word count, type, size.", "Open SFTP (F3) on a connected server, select a file or folder, press a, and pick an action.", ["ui", "ssh_exec"], lazy sftp_tools::ui, sftp_tools::run),
    b!("snippets", "Snippets", "Save commands under a name and run them on the active server.", "Snippets are stored encrypted in this plugin's vault: unlock the vault first (Ctrl+P, 'Unlock vault'). Destructive commands are refused.", ["ui", "ssh_exec", "vault"], lazy more::snippets_ui, more::snippets),
    b!("server-notes", "Server notes", "Keep notes per server, stored encrypted.", "Unlock the vault first (Ctrl+P, 'Unlock vault').", ["ui", "vault"], lazy more::notes_ui, more::server_notes),
    b!("fleet-exec", "Fleet exec", "Run one read-only command on all connected servers at once.", "Destructive or privileged commands are refused.", ["ui", "servers_read", "ssh_exec"], lazy more::fleet_exec_ui, more::fleet_exec),
    b!("net-probe", "Network probe", "Check TCP ports from this machine, with latency.", "The check runs on your computer, not on a server.", ["ui"], lazy more::net_probe_ui, more::net_probe),
    b!("web-check", "Web check", "Check a web address: status, time, size.", "The request is made by Tersh (permission network).", ["ui", "network"], lazy more::web_check_ui, more::web_check),
    b!("ssh-export", "SSH config export", "Writes your servers as an OpenSSH config file in your home folder.", "It never touches your real ~/.ssh/config.", ["ui", "servers_read"], lazy more::ssh_export_ui, more::ssh_export),
    b!("ai-chat", "AI chat", "Chat with an AI (OpenAI-compatible, Ollama, LM Studio, OpenRouter, Anthropic) and ask it about the active server.", "First run 'Set up the AI provider': the API key is stored encrypted in this plugin's vault (unlock the vault first with Ctrl+P, 'Unlock vault'). The AI only suggests commands: nothing is ever executed for you. 'Ask the AI about the active server' sends a status report (no secrets) after you type yes.", ["ui", "ssh_exec", "metrics", "vault", "network"], lazy ai::ui, ai::run),
];

pub fn find(id: &str) -> Option<&'static Bundled> {
    BUNDLED.iter().find(|b| b.id == id)
}

/// Commands, tools and actions of a lazy built-in plugin, known without starting it.
pub fn static_ui(id: &str) -> Option<StaticUi> {
    find(id).filter(|b| b.lazy).map(|b| (b.ui)())
}

pub fn is_lazy(id: &str) -> bool {
    find(id).is_some_and(|b| b.lazy)
}

/// Plain-language instructions shown in the Plugins screen.
pub fn usage_text(b: &Bundled) -> String {
    let ui = (b.ui)();
    let mut s = String::from("Enable it first: Plugins screen (F6), Enter on this plugin (or A to enable all built-in plugins).\n");
    if !ui.commands.is_empty() {
        s += "\n1. Connect to a server in the Servers screen (Enter on it) when the command works on a server.\n2. Press Ctrl+P (command palette) and type a word of the command.\n3. Pick the entry that starts with \"Plugin ";
        s += b.id;
        s += ":\". The result opens in a window; press any key to close it.\n\nCommands:\n";
        for (_, t) in &ui.commands {
            s += &format!("  - {t}\n");
        }
    }
    if !ui.admin_tools.is_empty() {
        s += "\nOpen Admin (F5), go to the Shell tab, press Ctrl+T repeatedly to cycle through the tools, then Enter to run the one shown.\n\nTools:\n";
        for (_, t, _) in &ui.admin_tools {
            s += &format!("  - {t}\n");
        }
    }
    if !ui.sftp_actions.is_empty() {
        s += "\nActions in the SFTP explorer (F3): select a file or folder and press a.\n\nActions:\n";
        for (_, t) in &ui.sftp_actions {
            s += &format!("  - {t}\n");
        }
    }
    if !b.hint.is_empty() {
        s += &format!("\nGood to know: {}\n", b.hint);
    }
    s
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
        "id = \"{id}\"\nname = \"{name}\"\nversion = \"{VERSION}\"\nauthor = \"yolezz\"\ndescription = \"{desc}\"\napi = \">=1.0.0,<2.0.0\"\nentry = \"@self\"\nargs = [\"--plugin\", \"{id}\"]\npermissions = [{perms}]\nusage = '''\n{usage}'''\n",
        id = b.id,
        name = b.name,
        desc = b.description.replace('"', "\\\""),
        usage = usage_text(b),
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
            assert!(
                m.usage.contains("Plugins screen (F6)"),
                "{} has usage text",
                b.id
            );
        }
        assert!(BUNDLED.len() >= 25);
    }

    #[test]
    fn lazy_plugins_declare_what_they_register() {
        for b in BUNDLED {
            let ui = (b.ui)();
            let n = ui.commands.len() + ui.admin_tools.len() + ui.sftp_actions.len();
            assert_eq!(
                b.lazy,
                n > 0,
                "{}: lazy plugins need static UI, eager ones none",
                b.id
            );
        }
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
