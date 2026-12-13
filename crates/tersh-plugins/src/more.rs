//! Small plugins that keep data in their encrypted vault or act on all servers.

use crate::common::{register, run_script, server_of, StaticUi};
use crate::sdk::{self, Event, Host};
use serde_json::Value;
use std::collections::BTreeMap;
use std::net::ToSocketAddrs;
use std::time::{Duration, Instant};

fn report(h: &mut Host, what: &str, e: String) -> Result<(), String> {
    if e == "closed" {
        return Err(e);
    }
    h.notify(&format!("{what}: {e}"));
    Ok(())
}

// ------------------------------------------------------------------ snippets

pub fn snippets_ui() -> StaticUi {
    StaticUi::commands(&[
        ("add", "Add a snippet"),
        ("run", "Run a snippet on the active server"),
        ("list", "List snippets"),
        ("delete", "Delete a snippet"),
    ])
}

fn load_snippets(h: &mut Host) -> Result<BTreeMap<String, String>, String> {
    Ok(h.vault_get("snippets")?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

fn save_snippets(h: &mut Host, m: &BTreeMap<String, String>) -> Result<(), String> {
    h.vault_set(
        "snippets",
        &serde_json::to_string(m).map_err(|e| e.to_string())?,
    )
}

fn snippet_command(h: &mut Host, ev: &Event) -> Result<(), String> {
    match ev.data["name"].as_str().unwrap_or("") {
        "add" => {
            let Some(name) = h.ask("Snippet name", "", false)? else {
                return Ok(());
            };
            let Some(cmd) = h.ask(
                "Command to save (run later on a server; destructive commands are refused)",
                "",
                false,
            )?
            else {
                return Ok(());
            };
            let mut m = load_snippets(h)?;
            m.insert(name.trim().to_string(), cmd);
            save_snippets(h, &m)?;
            h.notify("Snippet saved");
        }
        "list" => {
            let m = load_snippets(h)?;
            let text = if m.is_empty() {
                "No snippet yet. Use 'Add a snippet'.".to_string()
            } else {
                m.iter()
                    .map(|(k, v)| format!("{k}: {v}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            h.show_text("Snippets", &text);
        }
        "delete" => {
            let m = load_snippets(h)?;
            let Some(name) = h.ask(
                &format!(
                    "Snippet to delete ({})",
                    m.keys().cloned().collect::<Vec<_>>().join(", ")
                ),
                "",
                false,
            )?
            else {
                return Ok(());
            };
            let mut m = m;
            if m.remove(name.trim()).is_some() {
                save_snippets(h, &m)?;
                h.notify("Snippet deleted");
            } else {
                h.notify("No such snippet");
            }
        }
        "run" => {
            let m = load_snippets(h)?;
            if m.is_empty() {
                h.notify("No snippet yet");
                return Ok(());
            }
            let Some(name) = h.ask(
                &format!(
                    "Snippet to run ({})",
                    m.keys().cloned().collect::<Vec<_>>().join(", ")
                ),
                "",
                false,
            )?
            else {
                return Ok(());
            };
            match m.get(name.trim()) {
                Some(cmd) => run_script(h, ev, name.trim(), cmd),
                None => h.notify("No such snippet"),
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn snippets() -> Result<(), String> {
    let mut h = sdk::connect("snippets")?;
    register(&mut h, &snippets_ui())?;
    loop {
        let Some(ev) = h.next_event(Duration::from_secs(3600))? else {
            continue;
        };
        if ev.name == "command" {
            if let Err(e) = snippet_command(&mut h, &ev) {
                report(&mut h, "snippets", e)?;
            }
        }
    }
}

// -------------------------------------------------------------- server notes

pub fn notes_ui() -> StaticUi {
    StaticUi::commands(&[
        ("show", "Show the notes of the active server"),
        ("add", "Add a line to the notes"),
        ("clear", "Delete the notes"),
    ])
}

fn notes_command(h: &mut Host, ev: &Event) -> Result<(), String> {
    let Some((id, name)) = server_of(ev) else {
        h.notify("Connect to a server first");
        return Ok(());
    };
    let key = format!("notes:{id}");
    let cur = h.vault_get(&key)?.unwrap_or_default();
    match ev.data["name"].as_str().unwrap_or("") {
        "show" => h.show_text(
            &format!("Notes — {name}"),
            if cur.is_empty() {
                "No notes yet. Use 'Add a line to the notes'."
            } else {
                &cur
            },
        ),
        "add" => {
            let Some(line) = h.ask(&format!("Note for {name}"), "", false)? else {
                return Ok(());
            };
            h.vault_set(
                &key,
                &format!("{cur}{}- {line}", if cur.is_empty() { "" } else { "\n" }),
            )?;
            h.notify("Note added");
        }
        "clear" => {
            let answer = h.ask(
                &format!("Type yes to delete all notes of {name}"),
                "",
                false,
            )?;
            if answer.as_deref() == Some("yes") {
                h.vault_delete(&key)?;
                h.notify("Notes deleted");
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn server_notes() -> Result<(), String> {
    let mut h = sdk::connect("server-notes")?;
    register(&mut h, &notes_ui())?;
    loop {
        let Some(ev) = h.next_event(Duration::from_secs(3600))? else {
            continue;
        };
        if ev.name == "command" {
            if let Err(e) = notes_command(&mut h, &ev) {
                report(&mut h, "notes", e)?;
            }
        }
    }
}

// ---------------------------------------------------------------- fleet exec

pub fn fleet_exec_ui() -> StaticUi {
    StaticUi::commands(&[("run", "Run a read-only command on ALL connected servers")])
}

pub fn fleet_exec() -> Result<(), String> {
    let mut h = sdk::connect("fleet-exec")?;
    register(&mut h, &fleet_exec_ui())?;
    loop {
        let Some(ev) = h.next_event(Duration::from_secs(3600))? else {
            continue;
        };
        if ev.name != "command" {
            continue;
        }
        let Some(cmd) = h.ask(
            "Command to run on every connected server (destructive commands are refused)",
            "uptime",
            false,
        )?
        else {
            continue;
        };
        let servers: Vec<Value> = h
            .list_servers()?
            .into_iter()
            .filter(|s| s["connected"].as_bool() == Some(true))
            .collect();
        if servers.is_empty() {
            h.notify("No connected server");
            continue;
        }
        let mut out = String::new();
        for s in &servers {
            let (Some(id), Some(name)) = (s["id"].as_str(), s["name"].as_str()) else {
                continue;
            };
            out += &format!("== {name}\n");
            match h.exec(id, &cmd) {
                Ok(r) => out += &r.combined(),
                Err(e) if e == "closed" => return Ok(()),
                Err(e) => out += &format!("error: {e}"),
            }
            out += "\n\n";
        }
        h.show_text(&format!("$ {cmd} — {} servers", servers.len()), &out);
    }
}

// ----------------------------------------------------------------- net probe

pub fn net_probe_ui() -> StaticUi {
    StaticUi::commands(&[(
        "tcp",
        "Check TCP ports from this machine (host:port[,port...])",
    )])
}

/// `host:22,80` -> ("host", [22, 80]); a bare host means port 22.
pub fn parse_target(input: &str) -> Option<(String, Vec<u16>)> {
    let input = input.trim();
    let (host, ports) = match input.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') => (h, p),
        _ => (input, "22"),
    };
    let ports: Vec<u16> = ports
        .split(',')
        .map(|p| p.trim().parse().ok())
        .collect::<Option<_>>()?;
    (!host.is_empty() && !ports.is_empty() && ports.len() <= 20 && ports.iter().all(|p| *p > 0))
        .then(|| (host.to_string(), ports))
}

fn tcp_check(host: &str, port: u16) -> String {
    let start = Instant::now();
    match (host, port).to_socket_addrs() {
        Err(e) => format!("{host}:{port}  cannot resolve ({e})"),
        Ok(mut a) => match a.next() {
            None => format!("{host}:{port}  no address"),
            Some(addr) => match std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(3))
            {
                Ok(_) => format!(
                    "{host}:{port}  open ({} ms) via {addr}",
                    start.elapsed().as_millis()
                ),
                Err(e) => format!("{host}:{port}  closed or filtered ({e})"),
            },
        },
    }
}

pub fn net_probe() -> Result<(), String> {
    let mut h = sdk::connect("net-probe")?;
    register(&mut h, &net_probe_ui())?;
    loop {
        let Some(ev) = h.next_event(Duration::from_secs(3600))? else {
            continue;
        };
        if ev.name != "command" {
            continue;
        }
        let Some(t) = h.ask(
            "Target: host:port or host:port,port,port",
            "example.org:443",
            false,
        )?
        else {
            continue;
        };
        match parse_target(&t) {
            Some((host, ports)) => {
                let lines: Vec<String> = ports.iter().map(|p| tcp_check(&host, *p)).collect();
                h.show_text("TCP check (from this machine)", &lines.join("\n"));
            }
            None => h.notify("Expected host:port, for example example.org:443"),
        }
    }
}

// ----------------------------------------------------------------- web check

pub fn web_check_ui() -> StaticUi {
    StaticUi::commands(&[("get", "Check a web address (status, time, size)")])
}

pub fn normalize_url(input: &str) -> String {
    let t = input.trim();
    if t.starts_with("http://") || t.starts_with("https://") {
        t.to_string()
    } else {
        format!("https://{t}")
    }
}

pub fn web_check() -> Result<(), String> {
    let mut h = sdk::connect("web-check")?;
    register(&mut h, &web_check_ui())?;
    loop {
        let Some(ev) = h.next_event(Duration::from_secs(3600))? else {
            continue;
        };
        if ev.name != "command" {
            continue;
        }
        let Some(u) = h.ask("Address to check", "https://example.org", false)? else {
            continue;
        };
        let url = normalize_url(&u);
        let start = Instant::now();
        match h.http("GET", &url, &[], None, 20) {
            Ok((status, body)) => {
                let head: String = body.chars().take(300).collect();
                h.show_text(
                    &url,
                    &format!(
                        "status: {status}\ntime: {} ms\nbody: {} bytes\n\n{head}",
                        start.elapsed().as_millis(),
                        body.len()
                    ),
                );
            }
            Err(e) if e == "closed" => return Ok(()),
            Err(e) => h.notify(&format!("web-check: {e}")),
        }
    }
}

// ----------------------------------------------------------------- ssh export

pub fn ssh_export_ui() -> StaticUi {
    StaticUi::commands(&[("export", "Export the servers as an OpenSSH config file")])
}

/// OpenSSH `Host` blocks for a list of servers (no secrets involved).
pub fn ssh_config(servers: &[Value]) -> String {
    let mut out = String::from(
        "# Generated by Tersh (plugin ssh-export). Review it before adding it to ~/.ssh/config.\n",
    );
    for s in servers {
        let (Some(name), Some(host)) = (s["name"].as_str(), s["host"].as_str()) else {
            continue;
        };
        let alias: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        out += &format!(
            "\nHost {alias}\n    HostName {host}\n    Port {}\n",
            s["port"].as_u64().unwrap_or(22)
        );
        if let Some(u) = s["user"].as_str() {
            out += &format!("    User {u}\n");
        }
    }
    out
}

pub fn ssh_export() -> Result<(), String> {
    let mut h = sdk::connect("ssh-export")?;
    register(&mut h, &ssh_export_ui())?;
    loop {
        let Some(ev) = h.next_event(Duration::from_secs(3600))? else {
            continue;
        };
        if ev.name != "command" {
            continue;
        }
        let servers = h.list_servers()?;
        let dir = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| ".".into());
        let path = dir.join("tersh-ssh-config.txt");
        match std::fs::write(&path, ssh_config(&servers)) {
            Ok(()) => h.notify(&format!(
                "{} servers exported to {}",
                servers.len(),
                path.display()
            )),
            Err(e) => h.notify(&format!("export failed: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn target_parsing() {
        assert_eq!(
            parse_target("example.org:443"),
            Some(("example.org".into(), vec![443]))
        );
        assert_eq!(
            parse_target("10.0.0.5:22,80, 443"),
            Some(("10.0.0.5".into(), vec![22, 80, 443]))
        );
        assert_eq!(parse_target("host"), Some(("host".into(), vec![22])));
        assert!(
            parse_target(":80").is_none()
                && parse_target("h:abc").is_none()
                && parse_target("h:0").is_none()
        );
    }

    #[test]
    fn urls_and_ssh_config() {
        assert_eq!(normalize_url("example.org"), "https://example.org");
        assert_eq!(
            normalize_url("http://localhost:8080"),
            "http://localhost:8080"
        );
        let c = ssh_config(&[
            json!({"name": "web 1", "host": "10.0.0.5", "port": 2200, "user": "deploy"}),
            json!({"name": "x"}),
        ]);
        assert!(c.contains("Host web-1\n    HostName 10.0.0.5\n    Port 2200\n    User deploy"));
        assert_eq!(
            c.matches("Host ").count(),
            1,
            "one block, the server without a host is skipped"
        );
    }

    #[test]
    fn local_tcp_check_reports_state() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(tcp_check("127.0.0.1", port).contains("open"));
        drop(l);
        assert!(tcp_check("127.0.0.1", port).contains("closed"));
    }
}
