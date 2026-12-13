//! Actions added to the SFTP explorer (press `a` there).

use crate::common::{register, StaticUi};
use crate::sdk::{self, shell_quote};
use std::time::Duration;

const ACTIONS: &[(&str, &str)] = &[
    ("sha256", "SHA-256 checksum"),
    ("stat", "File details (stat)"),
    ("head", "Preview first 40 lines"),
    ("tail", "Show last 40 lines"),
    ("wc", "Count lines, words, bytes"),
    ("type", "Detect file type"),
    ("du", "Size on disk"),
    ("ls", "Detailed listing of the folder"),
];

/// The remote command for an action, with every path quoted. Pure, tested.
pub fn command_for(action: &str, dir: &str, file: Option<&str>) -> Option<String> {
    let target = match file {
        Some(f) => format!("{}/{}", dir.trim_end_matches('/'), f),
        None => dir.to_string(),
    };
    let t = shell_quote(&target);
    Some(match action {
        "sha256" => format!("sha256sum {t} 2>&1 || shasum -a 256 {t} 2>&1"),
        "stat" => format!("stat {t} 2>&1"),
        "head" => format!("head -n 40 {t} 2>&1"),
        "tail" => format!("tail -n 40 {t} 2>&1"),
        "wc" => format!("wc -lwc {t} 2>&1"),
        "type" => format!("file {t} 2>&1"),
        "du" => format!("du -sh {t} 2>&1"),
        "ls" => format!("ls -la {} 2>&1", shell_quote(dir)),
        _ => return None,
    })
}

pub fn ui() -> StaticUi {
    StaticUi {
        sftp_actions: ACTIONS
            .iter()
            .map(|(n, t)| (n.to_string(), t.to_string()))
            .collect(),
        ..Default::default()
    }
}

pub fn run() -> Result<(), String> {
    let mut h = sdk::connect("sftp-tools")?;
    register(&mut h, &ui())?;
    loop {
        let Some(ev) = h.next_event(Duration::from_secs(3600))? else {
            continue;
        };
        if ev.name != "sftp_action" {
            continue;
        }
        let action = ev.data["name"].as_str().unwrap_or("");
        let (Some(server), Some(dir)) = (ev.data["server_id"].as_str(), ev.data["path"].as_str())
        else {
            continue;
        };
        let Some(cmd) = command_for(action, dir, ev.data["file"].as_str()) else {
            continue;
        };
        let title = ACTIONS
            .iter()
            .find(|a| a.0 == action)
            .map(|a| a.1)
            .unwrap_or("SFTP");
        match h.exec(server, &cmd) {
            Ok(r) => h.show_text(title, &r.combined()),
            Err(e) if e == "closed" => return Ok(()),
            Err(e) => h.notify(&format!("{title}: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_quoted() {
        let c = command_for("sha256", "/srv/my dir", Some("a'b; x")).unwrap();
        assert!(c.contains("'/srv/my dir/a'\\''b; x'"), "{c}");
        assert!(command_for("nope", "/", None).is_none());
        assert_eq!(
            command_for("du", "/var/", None).unwrap(),
            "du -sh '/var/' 2>&1"
        );
    }

    #[test]
    fn commands_pass_the_guard() {
        for (a, _) in ACTIONS {
            assert!(
                !tersh_core::admin::is_dangerous(&command_for(a, "/tmp", Some("f.txt")).unwrap()),
                "{a}"
            );
        }
    }
}
