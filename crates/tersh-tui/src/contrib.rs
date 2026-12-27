//! UI contributions of plugins: actions, key bindings, status texts and text overrides.

use crate::app::{App, Modal, Screen};
use crate::util_more::key_spec_of;
use ratatui::crossterm::event::KeyEvent;
use tersh_core::keybindings::{self, KeySpec};
use tersh_core::plugin::HostMessage;

pub const MAX_ACTIONS: usize = 64;
pub const MAX_PANELS: usize = 16;

#[derive(Debug, Clone)]
pub struct Action {
    pub plugin: String,
    pub name: String,
    pub title: String,
    pub places: Vec<String>,
    /// Key suggested by the plugin; the user's choice in Settings wins.
    pub key: Option<String>,
}

impl Action {
    pub fn id(&self) -> String {
        format!("{}/{}", self.plugin, self.name)
    }

    pub fn is_in(&self, place: &str) -> bool {
        self.places.iter().any(|p| p == place)
    }
}

/// A key works on the screens its action lists. An action that lists no screen
/// (palette or status bar only) works everywhere but in the terminal, whose
/// keys belong to the shell.
fn key_applies(a: &Action, screen: Screen) -> bool {
    let screenless = a.places.iter().all(|p| Screen::from_slug(p).is_none());
    a.is_in(screen.slug()) || (screenless && screen != Screen::Terminal)
}

/// Removes control characters (escape sequences) and limits the length.
pub fn clean(s: &str, max: usize) -> String {
    s.chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .take(max)
        .collect()
}

pub fn valid_place(p: &str) -> bool {
    p == "palette" || p == "statusbar" || Screen::from_slug(p).is_some()
}

/// `hint`, `hint.<screen>`, `help.<screen>`, `tab.<screen>` or `title.<screen>`.
pub fn valid_slot(slot: &str) -> bool {
    match slot.split_once('.') {
        None => slot == "hint",
        Some((kind, screen)) => {
            matches!(kind, "hint" | "help" | "tab" | "title") && Screen::from_slug(screen).is_some()
        }
    }
}

/// A suggested key must not be able to replace an ordinary key of a screen.
pub fn valid_suggested_key(key: &str) -> bool {
    KeySpec::parse(key).is_ok_and(|k| k.ctrl || k.alt || matches!(k.key.as_str(), "f11" | "f12"))
}

fn ok() -> HostMessage {
    HostMessage::Ok { data: true.into() }
}

fn err(m: impl Into<String>) -> HostMessage {
    HostMessage::Error { message: m.into() }
}

impl App {
    pub fn add_action(
        &mut self,
        plugin: &str,
        name: String,
        title: String,
        places: Vec<String>,
        key: Option<String>,
    ) -> HostMessage {
        if let Some(bad) = places.iter().find(|p| !valid_place(p)) {
            return err(format!("unknown place '{}'", clean(bad, 40)));
        }
        if places.is_empty() {
            return err("an action needs at least one place");
        }
        if key.as_deref().is_some_and(|k| !valid_suggested_key(k)) {
            return err("a suggested key must use ctrl or alt, or be f11 or f12");
        }
        let actions = &mut self.plugin_ui.actions;
        actions.retain(|a| !(a.plugin == plugin && a.name == name));
        if actions.iter().filter(|a| a.plugin == plugin).count() >= MAX_ACTIONS {
            return err("too many actions");
        }
        actions.push(Action {
            plugin: plugin.to_string(),
            name,
            title: clean(&title, 80).replace('\n', " "),
            places,
            key,
        });
        self.dirty = true;
        ok()
    }

    pub fn set_status(&mut self, plugin: &str, text: Option<String>) -> HostMessage {
        match text.filter(|t| !t.is_empty()) {
            Some(t) => {
                let t = clean(&t, 60).replace('\n', " ");
                self.plugin_ui.status.insert(plugin.to_string(), t);
            }
            None => {
                self.plugin_ui.status.remove(plugin);
            }
        }
        self.dirty = true;
        ok()
    }

    /// Replaces a text of the interface; an empty text restores the original.
    pub fn ui_override(&mut self, plugin: &str, slot: String, text: String) -> HostMessage {
        if !valid_slot(&slot) {
            return err(
                "unknown slot (hint, hint.<screen>, help.<screen>, tab.<screen>, title.<screen>)",
            );
        }
        if text.is_empty() {
            self.plugin_ui.overrides.remove(&slot);
        } else {
            let max = if slot.starts_with("help.") { 2000 } else { 80 };
            self.plugin_ui
                .overrides
                .insert(slot, (plugin.to_string(), clean(&text, max)));
        }
        self.dirty = true;
        ok()
    }

    /// Rebinds a built-in global action (permission `config`).
    pub fn set_keybinding(&mut self, action: String, key: String) -> HostMessage {
        let mut ov = self.config.keybindings.clone();
        ov.insert(action, key);
        match keybindings::resolve(&ov) {
            Ok(keys) => {
                self.keys = keys;
                self.config.keybindings = ov;
                self.save_config();
                self.dirty = true;
                ok()
            }
            Err(e) => err(e.to_string()),
        }
    }

    pub fn override_text(&self, slot: &str) -> Option<&str> {
        self.plugin_ui.overrides.get(slot).map(|(_, t)| t.as_str())
    }

    pub fn action_key(&self, a: &Action) -> Option<String> {
        self.config
            .plugin_keys
            .get(&a.id())
            .cloned()
            .or_else(|| a.key.clone())
    }

    /// Opens the list of plugin actions of the current screen.
    pub fn open_actions(&mut self) {
        let place = self.screen.slug();
        if self
            .plugin_ui
            .actions
            .iter()
            .any(|a| a.is_in(place) || a.is_in("statusbar"))
        {
            self.modal = Modal::Palette {
                input: format!("Action [{place}]:"),
                sel: 0,
            };
        } else {
            self.notify("no plugin action on this screen", false);
        }
    }

    /// Runs the plugin action bound to this key, if one applies here.
    pub fn plugin_key(&mut self, k: &KeyEvent) -> bool {
        let Some(pressed) = key_spec_of(k) else {
            return false;
        };
        // Built-in global keys (and ctrl+c) always win.
        if self.keys.values().any(|b| *b == pressed) || (pressed.ctrl && pressed.key == "c") {
            return false;
        }
        let found = self.plugin_ui.actions.iter().find(|a| {
            key_applies(a, self.screen)
                && self
                    .action_key(a)
                    .and_then(|s| KeySpec::parse(&s).ok())
                    .is_some_and(|s| s == pressed)
        });
        let Some((plugin, name)) = found.map(|a| (a.plugin.clone(), a.name.clone())) else {
            return false;
        };
        self.run_action(&plugin, &name);
        true
    }

    pub fn run_action(&mut self, plugin: &str, name: &str) {
        let conn = self.active_conn();
        let sftp = conn.and_then(|c| c.sftp.as_ref());
        let data = serde_json::json!({
            "name": name,
            "screen": self.screen.slug(),
            "server_id": conn.map(|c| c.server.id.clone()),
            "server_name": conn.map(|c| c.server.name.clone()),
            "path": sftp.map(|s| s.cwd.clone()),
            "file": sftp.and_then(|s| s.entries.get(s.sel)).map(|e| e.name.clone()),
        });
        self.send_plugin_event(plugin, "action", data);
    }

    /// The usage window of a plugin, with its current commands, actions and keys.
    pub fn show_usage(&mut self, id: &str) {
        let Some(p) = self.plugin_cache.iter().find(|p| p.manifest.id == id) else {
            return;
        };
        let m = &p.manifest;
        let usage = if m.usage.trim().is_empty() {
            "This plugin has no usage text."
        } else {
            m.usage.as_str()
        };
        let mut text = format!("{}\n\n{}", m.description, usage);
        let mut lines: Vec<String> = self
            .plugin_ui
            .actions
            .iter()
            .filter(|a| a.plugin == id)
            .map(|a| {
                let key = self.action_key(a).unwrap_or_else(|| "no key".into());
                format!("  - {} [{}] in: {}", a.title, key, a.places.join(", "))
            })
            .collect();
        lines.extend(
            self.plugin_ui
                .commands
                .iter()
                .filter(|c| c.0 == id)
                .map(|c| format!("  - {} (Ctrl+P)", c.2)),
        );
        if !lines.is_empty() {
            text += "\n\nRegistered now (F10 lists the actions of a screen):\n";
            text += &lines.join("\n");
        }
        self.modal = Modal::Text {
            title: clean(&format!("How to use: {}", m.name), 80),
            lines: crate::docs::wrap(&clean(&text, 20_000), 96),
            scroll: 0,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contributions_are_restricted() {
        assert!(valid_place("sftp") && valid_place("statusbar") && !valid_place("nowhere"));
        assert!(valid_slot("hint") && valid_slot("title.views") && !valid_slot("tab.x"));
        assert!(valid_suggested_key("ctrl+g") && valid_suggested_key("f12"));
        assert!(!valid_suggested_key("d") && !valid_suggested_key("enter"));
        assert_eq!(clean("a\x1b[2Jb\nc", 20), "a[2Jb\nc");
        let mut a = Action {
            plugin: "p".into(),
            name: "n".into(),
            title: "t".into(),
            places: vec!["palette".into(), "servers".into()],
            key: None,
        };
        assert!(key_applies(&a, Screen::Servers) && !key_applies(&a, Screen::Admin));
        a.places = vec!["palette".into()];
        assert!(key_applies(&a, Screen::Admin) && !key_applies(&a, Screen::Terminal));
    }
}
