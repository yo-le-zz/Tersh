//! Helpers shared by the plugins that run a read-only script on the server
//! the user is looking at and show the result in a dialog.

use crate::sdk::{self, Event, Host};
use serde_json::json;
use std::time::Duration;

pub struct Cmd {
    pub name: &'static str,
    pub title: &'static str,
    pub script: &'static str,
}

/// (server id, server name) carried by a `command` event.
pub fn server_of(ev: &Event) -> Option<(String, String)> {
    let id = ev.data["server_id"].as_str()?;
    Some((
        id.to_string(),
        ev.data["server_name"]
            .as_str()
            .unwrap_or("server")
            .to_string(),
    ))
}

pub fn run_script(h: &mut Host, ev: &Event, title: &str, script: &str) {
    let Some((id, name)) = server_of(ev) else {
        h.notify("Connect to a server first (Servers screen, Enter), then run the command again");
        return;
    };
    match h.exec(&id, script) {
        Ok(r) => h.show_text(&format!("{title} — {name}"), &r.combined()),
        Err(e) if e == "closed" => {}
        Err(e) => h.notify(&format!("{title}: {e}")),
    }
}

/// Registers one palette command per entry and runs its script on demand.
pub fn run_commands(plugin_id: &str, cmds: &[Cmd]) -> Result<(), String> {
    let mut h = sdk::connect(plugin_id)?;
    register(&mut h, &cmds_ui(cmds))?;
    loop {
        let Some(ev) = h.next_event(Duration::from_secs(3600))? else {
            continue;
        };
        if ev.name != "command" {
            continue;
        }
        let name = ev.data["name"].as_str().unwrap_or("").to_string();
        if let Some(c) = cmds.iter().find(|c| c.name == name) {
            run_script(&mut h, &ev, c.title, c.script);
        }
    }
}

/// Commands, admin tools and SFTP actions a plugin registers. Known without
/// running the plugin, so Tersh can show them and start the plugin only when needed.
#[derive(Default, Clone)]
pub struct StaticUi {
    pub commands: Vec<(String, String)>,
    pub admin_tools: Vec<(String, String, String)>,
    pub sftp_actions: Vec<(String, String)>,
}

impl StaticUi {
    pub fn commands(list: &[(&str, &str)]) -> Self {
        Self {
            commands: list
                .iter()
                .map(|(n, t)| (n.to_string(), t.to_string()))
                .collect(),
            ..Default::default()
        }
    }
}

pub fn cmds_ui(cmds: &[Cmd]) -> StaticUi {
    StaticUi {
        commands: cmds
            .iter()
            .map(|c| (c.name.to_string(), c.title.to_string()))
            .collect(),
        ..Default::default()
    }
}

pub fn register(h: &mut Host, ui: &StaticUi) -> Result<(), String> {
    for (n, t) in &ui.commands {
        h.call("add_command", json!({ "name": n, "title": t }))?;
    }
    for (n, t, c) in &ui.admin_tools {
        h.call(
            "add_admin_tool",
            json!({ "name": n, "title": t, "command": c }),
        )?;
    }
    for (n, t) in &ui.sftp_actions {
        h.call("add_sftp_action", json!({ "name": n, "title": t }))?;
    }
    Ok(())
}
