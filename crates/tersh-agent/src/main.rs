//! tersh-agent: samples detailed metrics on the server and keeps a persistent history.
//!
//!   tersh-agent run [--interval N] [--discoverable]   sample forever (run by systemd)
//!   tersh-agent query [N]        print the last N samples as JSON lines (N=1: the latest, cheap)
//!   tersh-agent status           print agent status as JSON
//!   tersh-agent install [--discoverable]   install this binary as a systemd service (needs root)
//!   tersh-agent uninstall        remove the service and the binary
//!   tersh-agent version
//!
//! The agent opens no network port, except UDP 47474 when `--discoverable` is
//! given (LAN discovery answers: name, SSH port, OS, host key fingerprint).
//! Tersh reaches it through SSH.

mod collect;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;
use tersh_core::agent::{self, Sample, Status, PROTOCOL};
use tersh_core::discovery;

const KEEP: usize = 720; // one hour at 5 s

fn state_dir() -> PathBuf {
    if let Some(d) =
        std::env::var_os("TERSH_AGENT_DIR").or_else(|| std::env::var_os("STATE_DIRECTORY"))
    {
        return PathBuf::from(d);
    }
    let sys = PathBuf::from(agent::STATE_DIR_SYSTEM);
    if std::fs::create_dir_all(&sys).is_ok()
        && std::fs::metadata(&sys)
            .map(|m| !m.permissions().readonly())
            .unwrap_or(false)
    {
        return sys;
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    home.join(".local/share/tersh-agent")
}

fn history_file() -> PathBuf {
    state_dir().join("history.jsonl")
}
fn latest_file() -> PathBuf {
    state_dir().join("latest.json")
}

fn read_lines(p: &Path) -> Vec<String> {
    std::fs::read_to_string(p)
        .map(|s| s.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

fn write_atomic(p: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = p.with_extension("tmp");
    std::fs::File::create(&tmp)?.write_all(data)?;
    std::fs::rename(&tmp, p)
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn run(args: &[String]) -> std::io::Result<()> {
    let interval = arg_value(args, "--interval")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(5)
        .clamp(1, 60);
    std::fs::create_dir_all(state_dir())?;
    if args.iter().any(|a| a == "--discoverable") {
        let info = collect::discovery_info();
        let stop = Arc::new(AtomicBool::new(false));
        std::thread::spawn(move || {
            if let Err(e) = discovery::serve(info, stop) {
                eprintln!("tersh-agent: discovery disabled: {e}");
            }
        });
    }
    let mut collector = collect::Collector::new();
    let mut count = read_lines(&history_file()).len();
    loop {
        let sample = collector.sample();
        // History keeps the compact part only; the detailed part goes to latest.json.
        let compact = Sample {
            t: sample.t,
            snap: sample.snap.clone(),
            ext: None,
        };
        if let (Ok(line), Ok(full)) = (
            serde_json::to_string(&compact),
            serde_json::to_string(&sample),
        ) {
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(history_file())?;
            writeln!(f, "{line}")?;
            count += 1;
            if count > KEEP + 200 {
                let lines = read_lines(&history_file());
                let keep = &lines[lines.len().saturating_sub(KEEP)..];
                write_atomic(&history_file(), (keep.join("\n") + "\n").as_bytes())?;
                count = keep.len();
            }
            write_atomic(&latest_file(), full.as_bytes())?;
        }
        std::thread::sleep(Duration::from_secs(interval));
    }
}

fn systemctl(args: &[&str]) -> Result<(), String> {
    let out = Command::new("systemctl")
        .args(args)
        .output()
        .map_err(|e| format!("systemctl: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn is_root() -> bool {
    Command::new("id")
        .arg("-u")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "0")
        .unwrap_or(false)
}

fn install(discoverable: bool) -> Result<(), String> {
    if !cfg!(target_os = "linux") {
        return Err("install is only supported on Linux".into());
    }
    if !is_root() {
        return Err("run as root: sudo tersh-agent install".into());
    }
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let dest = Path::new(agent::BIN_PATH);
    if me != dest {
        std::fs::copy(&me, dest).map_err(|e| format!("cannot copy to {}: {e}", dest.display()))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dest, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    std::fs::write(agent::UNIT_PATH, agent::unit_file_with(discoverable))
        .map_err(|e| format!("cannot write the unit: {e}"))?;
    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", "--now", "tersh-agent"])?;
    println!(
        "tersh-agent installed and started{}",
        if discoverable {
            " (discoverable on the LAN)"
        } else {
            ""
        }
    );
    Ok(())
}

fn uninstall() -> Result<(), String> {
    if !is_root() {
        return Err("run as root: sudo tersh-agent uninstall".into());
    }
    // The service may not exist: removal must still go on.
    let _ = systemctl(&["disable", "--now", "tersh-agent"]);
    let _ = std::fs::remove_file(agent::UNIT_PATH);
    let _ = std::fs::remove_file(agent::BIN_PATH);
    let _ = systemctl(&["daemon-reload"]);
    if Path::new("/usr/bin/tersh-agent").exists()
        && Path::new("/usr/lib/systemd/system/tersh-agent.service").exists()
    {
        println!("The service is stopped and disabled. The agent was installed by a package: remove it with `apt remove tersh-agent` or `dnf remove tersh-agent`.");
    } else {
        println!("tersh-agent uninstalled");
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("run") => {
            if let Err(e) = run(&args[1..]) {
                eprintln!("tersh-agent: {e}");
                std::process::exit(1);
            }
        }
        Some("query") => {
            let n: usize = args
                .get(1)
                .and_then(|a| a.parse().ok())
                .unwrap_or(120)
                .min(KEEP);
            if n <= 1 {
                if let Ok(s) = std::fs::read_to_string(latest_file()) {
                    println!("{}", s.trim());
                }
                return;
            }
            let lines = read_lines(&history_file());
            for l in &lines[lines.len().saturating_sub(n)..] {
                println!("{l}");
            }
        }
        Some("status") => {
            let st = Status {
                version: env!("CARGO_PKG_VERSION").into(),
                protocol: PROTOCOL,
                samples: read_lines(&history_file()).len(),
                interval_secs: 5,
            };
            println!("{}", serde_json::to_string(&st).unwrap_or_default());
        }
        Some("install") => {
            if let Err(e) = install(args.iter().any(|a| a == "--discoverable")) {
                eprintln!("tersh-agent: {e}");
                std::process::exit(1);
            }
        }
        Some("uninstall") => {
            if let Err(e) = uninstall() {
                eprintln!("tersh-agent: {e}");
                std::process::exit(1);
            }
        }
        Some("version") | Some("--version") => {
            println!("tersh-agent {}", env!("CARGO_PKG_VERSION"))
        }
        _ => {
            eprintln!(
                "usage: tersh-agent run | query [N] | status | install | uninstall | version"
            );
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn packaged_unit_file_is_in_sync() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../packaging/agent/tersh-agent.service"
        );
        let on_disk = std::fs::read_to_string(path).expect("packaging/agent/tersh-agent.service");
        assert_eq!(
            on_disk,
            tersh_core::agent::package_unit_file(),
            "regenerate the packaging unit file"
        );
    }

    #[test]
    fn conf_file_ships_a_valid_empty_default() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../packaging/agent/tersh-agent.conf"
        );
        let text = std::fs::read_to_string(path).unwrap();
        assert!(text.lines().any(|l| l == "TERSH_AGENT_ARGS="));
    }
}
