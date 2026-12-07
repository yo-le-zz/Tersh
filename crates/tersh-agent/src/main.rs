//! tersh-agent: samples metrics on the server and keeps a persistent history.
//!
//!   tersh-agent run            sample forever (run by systemd)
//!   tersh-agent query [N]      print the last N samples as JSON lines
//!   tersh-agent status         print agent status as JSON
//!   tersh-agent version
//!
//! The agent opens no network port: Tersh reaches it through SSH.

use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use tersh_core::agent::{Sample, Status, PROTOCOL};
use tersh_core::metrics;

const INTERVAL: u64 = 5;
const KEEP: usize = 720; // one hour at 5 s

fn state_dir() -> PathBuf {
    if let Some(d) =
        std::env::var_os("TERSH_AGENT_DIR").or_else(|| std::env::var_os("STATE_DIRECTORY"))
    {
        return PathBuf::from(d);
    }
    let sys = PathBuf::from(tersh_core::agent::STATE_DIR_SYSTEM);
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

fn read_lines() -> Vec<String> {
    std::fs::read_to_string(history_file())
        .map(|s| s.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

fn sample_once() -> Option<Sample> {
    let out = Command::new("sh")
        .arg("-c")
        .arg(metrics::PROBE_COMMAND)
        .output()
        .ok()?;
    let snap = metrics::parse(&String::from_utf8_lossy(&out.stdout));
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(Sample { t, snap })
}

fn run() -> std::io::Result<()> {
    std::fs::create_dir_all(state_dir())?;
    let mut lines = read_lines();
    loop {
        if let Some(s) = sample_once() {
            if let Ok(j) = serde_json::to_string(&s) {
                lines.push(j);
                if lines.len() > KEEP {
                    let n = lines.len() - KEEP;
                    lines.drain(..n);
                }
                // Rewrite atomically so a crash never leaves a torn file.
                let tmp = history_file().with_extension("tmp");
                std::fs::File::create(&tmp)?.write_all((lines.join("\n") + "\n").as_bytes())?;
                std::fs::rename(&tmp, history_file())?;
            }
        }
        std::thread::sleep(Duration::from_secs(INTERVAL));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("run") => {
            if let Err(e) = run() {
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
            let lines = read_lines();
            for l in &lines[lines.len().saturating_sub(n)..] {
                println!("{l}");
            }
        }
        Some("status") => {
            let st = Status {
                version: env!("CARGO_PKG_VERSION").into(),
                protocol: PROTOCOL,
                samples: read_lines().len(),
                interval_secs: INTERVAL,
            };
            println!("{}", serde_json::to_string(&st).unwrap_or_default());
        }
        Some("version") | Some("--version") => {
            println!("tersh-agent {}", env!("CARGO_PKG_VERSION"))
        }
        _ => {
            eprintln!("usage: tersh-agent run | query [N] | status | version");
            std::process::exit(2);
        }
    }
}
