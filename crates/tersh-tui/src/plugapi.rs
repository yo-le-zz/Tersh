//! The extended plugin API: dialogs, themes, settings, servers, connections,
//! SFTP read/write, per-plugin encrypted vault and HTTP.

use crate::app::{App, ConfirmAction, DialogKind, Modal, PromptKind, Screen};
use tersh_core::config::Config;
use tersh_core::model::{Auth, Server};
use tersh_core::plugin::{HostMessage, PluginRequest};
use tersh_core::pluginvault::{master_from_vault, PluginVault};
use tersh_core::theme::{slug, Colors, Theme};
use tersh_ssh::sftp;
use tokio::sync::oneshot;

pub struct PendingWrite {
    pub server_id: String,
    pub path: String,
    pub text: String,
    pub reply: oneshot::Sender<HostMessage>,
}

fn ok(v: serde_json::Value) -> HostMessage {
    HostMessage::Ok { data: v }
}

fn err(m: impl Into<String>) -> HostMessage {
    HostMessage::Error { message: m.into() }
}

fn config_json(c: &Config) -> serde_json::Value {
    serde_json::json!({
        "theme": c.theme, "mouse": c.mouse, "notifications": c.notifications, "system_notifications": c.system_notifications,
        "graph_history_points": c.graph_history_points, "list_split_pct": c.list_split_pct,
    })
}

/// Applies a setting change; only a fixed list of keys can be changed.
pub fn apply_setting(
    c: &mut Config,
    themes: &[Theme],
    key: &str,
    v: &serde_json::Value,
) -> Result<(), String> {
    let bad = || format!("invalid value for '{key}'");
    match key {
        "theme" => {
            let n = v.as_str().ok_or_else(bad)?;
            if !themes.iter().any(|t| t.name == n) {
                return Err("unknown theme".into());
            }
            c.theme = n.to_string();
        }
        "mouse" => c.mouse = v.as_bool().ok_or_else(bad)?,
        "notifications" => c.notifications = v.as_bool().ok_or_else(bad)?,
        "system_notifications" => c.system_notifications = v.as_bool().ok_or_else(bad)?,
        "graph_history_points" => {
            let n = v.as_u64().ok_or_else(bad)?;
            if !(10..=3600).contains(&n) {
                return Err("graph_history_points must be between 10 and 3600".into());
            }
            c.graph_history_points = n as usize;
        }
        "list_split_pct" => {
            let n = v.as_u64().ok_or_else(bad)?;
            if !(20..=80).contains(&n) {
                return Err("list_split_pct must be between 20 and 80".into());
            }
            c.list_split_pct = n as u16;
        }
        _ => return Err(format!("unknown setting '{key}'")),
    }
    Ok(())
}

/// Applies `changes` (a JSON object) to a server record. Secrets cannot be changed this way.
pub fn apply_server_changes(s: &mut Server, changes: &serde_json::Value) -> Result<(), String> {
    let obj = changes.as_object().ok_or("changes must be an object")?;
    for (k, v) in obj {
        match k.as_str() {
            "name" => s.name = v.as_str().ok_or("name must be text")?.to_string(),
            "host" => s.host = v.as_str().ok_or("host must be text")?.to_string(),
            "user" => s.user = v.as_str().ok_or("user must be text")?.to_string(),
            "port" => {
                s.port = v
                    .as_u64()
                    .and_then(|n| u16::try_from(n).ok())
                    .ok_or("port must be 1-65535")?
            }
            "group" => s.group = v.as_str().map(str::to_string).filter(|g| !g.is_empty()),
            "favorite" => s.favorite = v.as_bool().ok_or("favorite must be true or false")?,
            "auto_reconnect" => {
                s.auto_reconnect = v.as_bool().ok_or("auto_reconnect must be true or false")?
            }
            "refresh_secs" => s.refresh_secs = v.as_u64().ok_or("refresh_secs must be a number")?,
            other => return Err(format!("cannot change '{other}'")),
        }
    }
    s.validate().map_err(|e| e.to_string())
}

impl App {
    fn plugin_vault(&mut self, pid: &str) -> Result<PluginVault, String> {
        if self.vault.is_none() {
            self.try_auto_unlock();
        }
        let file = self.paths.vault_file();
        let dir = self.paths.data_dir.join("plugin-vaults");
        let Some(v) = self.vault.as_mut() else {
            return Err(
                "the vault is locked: press Ctrl+P and choose 'Unlock vault', then try again"
                    .into(),
            );
        };
        let master = master_from_vault(v, &file).map_err(|e| e.to_string())?;
        PluginVault::open(&dir, pid, &master).map_err(|e| e.to_string())
    }

    pub fn remove_plugin_vault(&mut self, pid: &str) {
        // The file may not exist: that is fine.
        let _ = std::fs::remove_file(PluginVault::path_for(
            &self.paths.data_dir.join("plugin-vaults"),
            pid,
        ));
    }

    /// Handles every request that is not part of the first API generation.
    pub fn plugin_api_ext(
        &mut self,
        pid: String,
        req: PluginRequest,
        reply: oneshot::Sender<HostMessage>,
    ) {
        use PluginRequest::*;
        let busy = self.pending_dialog.is_some() || !matches!(self.modal, Modal::None);
        let msg = match req {
            AskUser { title, default, secret } => {
                if busy {
                    err("another dialog is open")
                } else {
                    self.modal = Modal::Prompt { title: format!("[{pid}] {title}"), input: default, kind: PromptKind::PluginAsk(secret) };
                    self.pending_dialog = Some((reply, DialogKind::Ask));
                    self.dirty = true;
                    return;
                }
            }
            GetTheme { name } => {
                let t = match name {
                    Some(n) => self.themes.iter().find(|t| t.name == n).cloned(),
                    None => Some(self.current_theme()),
                };
                match t {
                    Some(t) => ok(serde_json::json!({ "name": t.name, "author": t.author, "version": t.version, "colors": t.colors.to_json() })),
                    None => err("unknown theme"),
                }
            }
            PreviewTheme { colors } => match colors {
                None | Some(serde_json::Value::Null) => {
                    self.preview_theme = None;
                    self.dirty = true;
                    ok(true.into())
                }
                Some(c) => match Colors::from_json(&c) {
                    Ok(colors) => {
                        let mut t = Theme::builtin().remove(0);
                        t.name = "preview".into();
                        t.colors = colors;
                        self.preview_theme = Some(t);
                        self.dirty = true;
                        ok(true.into())
                    }
                    Err(e) => err(e.to_string()),
                },
            },
            SaveTheme { name, colors } => {
                let result = Colors::from_json(&colors).and_then(|c| {
                    let mut t = Theme::builtin().remove(0);
                    t.name = name.trim().to_string();
                    t.author = pid.clone();
                    t.colors = c;
                    t.validate()?;
                    let file = slug(&t.name);
                    if file.is_empty() || Theme::builtin().iter().any(|b| b.name == t.name) {
                        return Err(tersh_core::Error::Invalid("choose another name (built-in theme names are reserved)".into()));
                    }
                    std::fs::create_dir_all(self.paths.themes_dir()).map_err(|e| tersh_core::Error::io(self.paths.themes_dir(), e))?;
                    tersh_core::paths::write_private(&self.paths.themes_dir().join(format!("{file}.toml")), t.to_toml()?.as_bytes())?;
                    Ok(t.name)
                });
                match result {
                    Ok(n) => {
                        self.reload_themes();
                        ok(serde_json::json!({ "name": n }))
                    }
                    Err(e) => err(e.to_string()),
                }
            }
            GetConfig => ok(config_json(&self.config)),
            SetConfig { key, value } => match apply_setting(&mut self.config, &self.themes, &key, &value) {
                Ok(()) => {
                    self.save_config();
                    self.dirty = true;
                    ok(config_json(&self.config))
                }
                Err(e) => err(e),
            },
            AddServer { name, host, user, port, group, key_path } => {
                let auth = match key_path {
                    Some(p) => Auth::Key { path: p, passphrase_secret: None },
                    None => Auth::Agent,
                };
                let mut s = Server::new(&name, &host, &user, auth);
                if let Some(p) = port { s.port = p; }
                s.group = group.filter(|g| !g.is_empty());
                let id = s.id.clone();
                match self.inventory.add(s) {
                    Ok(()) => {
                        self.save_inventory();
                        ok(serde_json::json!({ "id": id }))
                    }
                    Err(e) => err(e.to_string()),
                }
            }
            UpdateServer { server_id, changes } => {
                let Some(s) = self.inventory.servers.iter_mut().find(|s| s.id == server_id) else { return self.send_reply(reply, err("unknown server")) };
                let backup = s.clone();
                match apply_server_changes(s, &changes) {
                    Ok(()) => {
                        self.save_inventory();
                        ok(true.into())
                    }
                    Err(e) => {
                        *s = backup;
                        err(e)
                    }
                }
            }
            RemoveServer { server_id } => {
                self.disconnect(&server_id);
                if self.inventory.remove(&server_id) {
                    self.save_inventory();
                    self.clamp_sel();
                    ok(true.into())
                } else {
                    err("unknown server")
                }
            }
            Connect { server_id } => {
                if self.inventory.get(&server_id).is_some() {
                    self.start_connect(&server_id);
                    ok(serde_json::json!({ "started": true }))
                } else {
                    err("unknown server")
                }
            }
            Disconnect { server_id } => {
                self.disconnect(&server_id);
                ok(true.into())
            }
            Goto { screen } => match Screen::from_slug(&screen) {
                Some(s) => {
                    self.goto(s);
                    ok(true.into())
                }
                None => err("unknown screen (servers, dashboard, sftp, terminal, admin, plugins, themes, settings, views)"),
            },
            ActiveServer => match self.active_conn() {
                Some(c) => ok(serde_json::json!({ "server_id": c.server.id, "server_name": c.server.name })),
                None => ok(serde_json::json!({ "server_id": null, "server_name": null })),
            },
            SftpRead { server_id, path, max_bytes } => {
                let Some(c) = self.conns.get(&server_id) else { return self.send_reply(reply, err("server is not connected")) };
                let session = c.session.clone();
                let max = max_bytes.unwrap_or(256 * 1024).min(4 * 1024 * 1024);
                self.rt.spawn(async move {
                    let m = match async { let f = session.open_sftp().await?; sftp::read_bytes(&f, &path, max).await }.await {
                        Ok(b) => ok(serde_json::json!({ "text": String::from_utf8_lossy(&b), "bytes": b.len() })),
                        Err(e) => err(e.to_string()),
                    };
                    let _ = reply.send(m);
                });
                return;
            }
            SftpWrite { server_id, path, text } => {
                let Some(c) = self.conns.get(&server_id) else { return self.send_reply(reply, err("server is not connected")) };
                if text.len() > 4 * 1024 * 1024 {
                    return self.send_reply(reply, err("text is larger than 4 MB"));
                }
                if busy || self.screen == Screen::Terminal {
                    // Keys typed in the shell must never confirm a write.
                    return self.send_reply(reply, err("the user is busy, try again later"));
                }
                let question = crate::contrib::clean(&format!(
                    "Plugin '{pid}' wants to write {} bytes to {path} on '{}'. Press y to allow.",
                    text.len(), c.server.name
                ), 600);
                self.pending_write = Some(PendingWrite { server_id, path, text, reply });
                self.modal = Modal::Confirm { text: question, action: ConfirmAction::PluginWrite };
                self.dirty = true;
                return;
            }
            VaultGet { key } => match self.plugin_vault(&pid) {
                Ok(v) => ok(serde_json::json!({ "value": v.get(&key) })),
                Err(e) => err(e),
            },
            VaultSet { key, value } => match self.plugin_vault(&pid).and_then(|mut v| v.set(&key, &value).map_err(|e| e.to_string())) {
                Ok(()) => ok(true.into()),
                Err(e) => err(e),
            },
            VaultDelete { key } => match self.plugin_vault(&pid).and_then(|mut v| v.delete(&key).map_err(|e| e.to_string())) {
                Ok(had) => ok(serde_json::json!({ "deleted": had })),
                Err(e) => err(e),
            },
            VaultList => match self.plugin_vault(&pid) {
                Ok(v) => ok(serde_json::json!({ "keys": v.keys() })),
                Err(e) => err(e),
            },
            HttpRequest { method, url, headers, body, timeout_secs } => {
                self.rt.spawn_blocking(move || {
                    let m = match tersh_net::http_request(&method, &url, &headers, body.as_deref(), timeout_secs.unwrap_or(60)) {
                        Ok(r) => ok(serde_json::json!({ "status": r.status, "body": r.body })),
                        Err(e) => err(e.to_string()),
                    };
                    let _ = reply.send(m);
                });
                return;
            }
            // First-generation requests are handled in plug.rs.
            _ => err("unsupported request"),
        };
        self.send_reply(reply, msg);
    }

    fn send_reply(&self, reply: oneshot::Sender<HostMessage>, msg: HostMessage) {
        // The plugin may have exited while waiting.
        let _ = reply.send(msg);
    }

    /// Answers a plugin waiting on a dialog once that dialog is gone, then
    /// opens the next waiting window.
    pub fn flush_dialog_reply(&mut self) {
        if !matches!(self.modal, Modal::None) {
            return;
        }
        // The window closed without a confirmation: the write is refused.
        if let Some(w) = self.pending_write.take() {
            let _ = w.reply.send(err("refused by the user"));
        }
        if let Some((reply, kind)) = self.pending_dialog.take() {
            let msg = match kind {
                DialogKind::Ask => ok(serde_json::json!({ "text": self.ask_answer.take() })),
                DialogKind::Text => ok(true.into()),
            };
            let _ = reply.send(msg);
        }
        if let Some((title, text, reply)) = self.text_queue.pop_front() {
            self.modal = Modal::Text {
                title,
                lines: crate::docs::wrap(&text, 100),
                scroll: 0,
            };
            self.pending_dialog = Some((reply, DialogKind::Text));
        }
    }

    pub fn run_plugin_write(&mut self) {
        let Some(w) = self.pending_write.take() else {
            return;
        };
        let Some(c) = self.conns.get(&w.server_id) else {
            let _ = w.reply.send(err("server is not connected"));
            return;
        };
        let session = c.session.clone();
        self.audit("plugin-write", &c.server.name, &w.path);
        self.rt.spawn(async move {
            let done = async {
                let f = session.open_sftp().await?;
                sftp::write_bytes(&f, &w.path, w.text.as_bytes()).await
            };
            let msg = match done.await {
                Ok(()) => ok(true.into()),
                Err(e) => err(e.to_string()),
            };
            let _ = w.reply.send(msg);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn settings_are_validated() {
        let mut c = Config::default();
        let themes = Theme::builtin();
        assert!(
            apply_setting(&mut c, &themes, "theme", &json!("nord")).is_ok() && c.theme == "nord"
        );
        assert!(apply_setting(&mut c, &themes, "theme", &json!("nope")).is_err());
        assert!(apply_setting(&mut c, &themes, "mouse", &json!(false)).is_ok() && !c.mouse);
        assert!(apply_setting(&mut c, &themes, "graph_history_points", &json!(5)).is_err());
        assert!(apply_setting(&mut c, &themes, "list_split_pct", &json!(50)).is_ok());
        assert!(
            apply_setting(&mut c, &themes, "repositories", &json!([])).is_err(),
            "unknown keys are refused"
        );
        assert!(apply_setting(&mut c, &themes, "mouse", &json!("yes")).is_err());
    }

    #[test]
    fn server_changes_are_validated_and_secrets_refused() {
        let mut s = Server::new("a", "h.example", "root", Auth::Agent);
        assert!(apply_server_changes(
            &mut s,
            &json!({"name": "b", "port": 2200, "favorite": true, "group": "prod"})
        )
        .is_ok());
        assert_eq!(
            (s.name.as_str(), s.port, s.favorite, s.group.as_deref()),
            ("b", 2200, true, Some("prod"))
        );
        assert!(apply_server_changes(&mut s, &json!({"password": "x"})).is_err());
        assert!(apply_server_changes(&mut s, &json!({"port": 70000})).is_err());
        assert!(apply_server_changes(&mut s, &json!({"host": "bad host"})).is_err());
        assert!(apply_server_changes(&mut s, &json!("nope")).is_err());
    }
}
