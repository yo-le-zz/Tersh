//! Plugins (runtime, permissions UI, host API) and the online catalog.

use crate::app::{App, ConfirmAction, Ev, Modal, PromptKind, Screen, VERSION};
use crate::contrib::{clean, MAX_PANELS};
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use tersh_core::admin::is_dangerous;
use tersh_core::plugin::{HostMessage, Permission, PluginRequest};
use tersh_core::repo::Kind;
use tersh_plugin::{Installed, PluginCall, PluginHandle};
use tersh_ssh::sftp;

fn ok(v: serde_json::Value) -> HostMessage {
    HostMessage::Ok { data: v }
}
fn err(m: impl Into<String>) -> HostMessage {
    HostMessage::Error { message: m.into() }
}

impl App {
    pub fn refresh_plugin_cache(&mut self) {
        self.plugin_cache = self.plugins.list();
    }

    /// Starts every enabled plugin. Lazy built-ins only register their commands
    /// (known statically) and are started the first time one is used.
    pub fn start_plugins(&mut self) {
        self.refresh_plugin_cache();
        for p in self.plugin_cache.clone() {
            if !p.enabled || p.problem.is_some() {
                continue;
            }
            let id = p.manifest.id.clone();
            if self.plugin_handles.get(&id).is_some_and(|h| h.is_running())
                || self.starting.contains(&id)
            {
                continue;
            }
            if p.manifest.entry == "@self" && tersh_plugins::is_lazy(&id) {
                self.register_static_ui(&id);
                continue;
            }
            self.spawn_plugin(p);
        }
    }

    fn register_static_ui(&mut self, id: &str) {
        let Some(ui) = tersh_plugins::static_ui(id) else {
            return;
        };
        self.forget_plugin_ui(id);
        for (n, t) in ui.commands {
            self.plugin_ui.commands.push((id.to_string(), n, t));
        }
        for (n, t, c) in ui.admin_tools {
            self.plugin_ui.admin_tools.push((id.to_string(), n, t, c));
        }
        for (n, t) in ui.sftp_actions {
            self.plugin_ui.sftp_actions.push((id.to_string(), n, t));
        }
    }

    fn spawn_plugin(&mut self, p: Installed) {
        let (calls, tx, id) = (
            self.plugin_calls_tx.clone(),
            self.tx(),
            p.manifest.id.clone(),
        );
        self.starting.insert(id.clone());
        self.rt.spawn(async move {
            let ev = match PluginHandle::spawn(&p, calls).await {
                Ok(h) => Ev::PluginStarted(id, h),
                Err(e) => Ev::PluginFailed(id, e.to_string()),
            };
            let _ = tx.send(ev);
        });
    }

    /// Delivers an event to a plugin, starting it first when it is not running.
    pub fn send_plugin_event(&mut self, id: &str, name: &str, data: serde_json::Value) {
        if let Some(h) = self.plugin_handles.get(id).filter(|h| h.is_running()) {
            h.send_direct(name, data);
            return;
        }
        let Some(p) = self
            .plugin_cache
            .iter()
            .find(|p| p.manifest.id == id && p.enabled && p.problem.is_none())
            .cloned()
        else {
            self.notify(format!("plugin '{id}' is not enabled"), true);
            return;
        };
        self.pending_events
            .entry(id.to_string())
            .or_default()
            .push((name.to_string(), data));
        if !self.starting.contains(id) {
            self.spawn_plugin(p);
        }
    }

    pub fn plugin_event(&self, name: &str, data: serde_json::Value) {
        for h in self.plugin_handles.values() {
            h.send_event(name, data.clone());
        }
    }

    pub fn enable_plugin(&mut self, id: &str, perms: Vec<Permission>) {
        self.audit("plugin-enable", "", &format!("{id} {perms:?}"));
        match self.plugins.enable(id, &perms) {
            Ok(()) => {
                if let Some(old) = self.plugin_handles.remove(id) {
                    old.stop();
                }
                self.start_plugins();
                self.notify(format!("plugin '{id}' enabled"), false);
            }
            Err(e) => self.notify(e.to_string(), true),
        }
    }

    /// Enables every built-in plugin (entry `@self`) with the permissions it asks for.
    pub fn enable_all_bundled(&mut self) {
        let mut n = 0;
        for p in self.plugins.list() {
            if p.manifest.entry == "@self" && !p.enabled && p.problem.is_none() {
                let perms: Vec<Permission> = p.manifest.permissions.iter().copied().collect();
                if self.plugins.enable(&p.manifest.id, &perms).is_ok() {
                    n += 1;
                }
            }
        }
        self.start_plugins();
        self.notify(format!("{n} built-in plugins enabled"), false);
    }

    pub fn disable_plugin(&mut self, id: &str) {
        self.audit("plugin-disable", "", id);
        if let Some(h) = self.plugin_handles.remove(id) {
            h.stop();
        }
        self.forget_plugin_ui(id);
        if let Err(e) = self.plugins.disable(id) {
            self.notify(e.to_string(), true);
        } else {
            self.notify(format!("plugin '{id}' disabled"), false);
        }
    }

    pub fn uninstall_plugin(&mut self, id: &str) {
        if let Some(h) = self.plugin_handles.remove(id) {
            h.stop();
        }
        self.forget_plugin_ui(id);
        match self.plugins.uninstall(id) {
            Ok(()) => {
                self.remove_plugin_vault(id);
                self.notify(format!("plugin '{id}' uninstalled"), false);
            }
            Err(e) => self.notify(e.to_string(), true),
        }
    }

    fn forget_plugin_ui(&mut self, id: &str) {
        let u = &mut self.plugin_ui;
        u.commands.retain(|c| c.0 != id);
        u.views.retain(|k, _| k.0 != id);
        u.panels.retain(|k, _| k.0 != id);
        u.actions.retain(|a| a.plugin != id);
        u.status.remove(id);
        u.overrides.retain(|_, v| v.0 != id);
        u.sftp_actions.retain(|c| c.0 != id);
        u.admin_tools.retain(|c| c.0 != id);
        u.exposed.retain(|c| c.0 != id);
    }

    pub fn on_plugin_call(&mut self, call: PluginCall) {
        let PluginCall {
            plugin_id: pid,
            req,
            reply,
        } = call;
        let msg = match req {
            PluginRequest::AddCommand { name, title } => { self.plugin_ui.commands.retain(|c| !(c.0 == pid && c.1 == name)); self.plugin_ui.commands.push((pid, name, title)); ok(true.into()) }
            PluginRequest::AddView { view, title, text, mut series } => {
                let key = (pid, view);
                let count = self.plugin_ui.views.keys().filter(|k| k.0 == key.0).count();
                if count >= MAX_PANELS && !self.plugin_ui.views.contains_key(&key) { err("too many views") }
                else {
                    series.truncate(1000);
                    self.plugin_ui.views.insert(key, (clean(&title, 40), clean(&text, 20_000), series));
                    ok(true.into())
                }
            }
            PluginRequest::AddPanel { panel, title, text, screen } => {
                let screen = screen.unwrap_or_else(|| "dashboard".into());
                let key = (pid, panel);
                let count = self.plugin_ui.panels.keys().filter(|k| k.0 == key.0).count();
                if Screen::from_slug(&screen).is_none() { err("unknown screen") }
                else if count >= MAX_PANELS && !self.plugin_ui.panels.contains_key(&key) { err("too many panels") }
                else {
                    self.plugin_ui.panels.insert(key, (clean(&title, 40), clean(&text, 2000), screen));
                    ok(true.into())
                }
            }
            PluginRequest::AddAction { name, title, places, key } => self.add_action(&pid, name, title, places, key),
            PluginRequest::SetStatus { text } => self.set_status(&pid, text),
            PluginRequest::UiOverride { slot, text } => self.ui_override(&pid, slot, text),
            PluginRequest::SetKeybinding { action, key } => self.set_keybinding(action, key),
            PluginRequest::AddSftpAction { name, title } => { self.plugin_ui.sftp_actions.retain(|c| !(c.0 == pid && c.1 == name)); self.plugin_ui.sftp_actions.push((pid, name, title)); ok(true.into()) }
            PluginRequest::AddAdminTool { name, title, command } => { self.plugin_ui.admin_tools.retain(|c| !(c.0 == pid && c.1 == name)); self.plugin_ui.admin_tools.push((pid, name, title, command)); ok(true.into()) }
            PluginRequest::SetTheme { name } => {
                if self.themes.iter().any(|t| t.name == name) { self.config.theme = name; self.save_config(); ok(true.into()) } else { err("unknown theme") }
            }
            PluginRequest::ListServers => ok(serde_json::Value::Array(self.inventory.servers.iter().map(|s| serde_json::json!({
                "id": s.id, "name": s.name, "host": s.host, "user": s.user, "port": s.port, "group": s.group, "connected": self.conns.contains_key(&s.id),
            })).collect())),
            PluginRequest::GetMetrics { server_id } => match self.conns.get(&server_id) {
                Some(c) => ok(serde_json::json!({
                    "snapshot": c.live.snap, "cpu_pct": c.live.derived.cpu_pct, "mem_used_pct": c.live.derived.mem_used_pct,
                    "net_rx_per_s": c.live.derived.net_rx_per_s, "net_tx_per_s": c.live.derived.net_tx_per_s,
                })),
                None => err("server is not connected"),
            },
            PluginRequest::Notify { text } => { self.notify(format!("[{pid}] {text}"), false); ok(true.into()) }
            PluginRequest::Exec { server_id, command } => {
                if command.len() > 8192 { err("command is longer than 8192 bytes") }
                else if is_dangerous(&command) { err("refused: destructive or privileged commands need the user, run them from the Admin shell") }
                else if let Some(c) = self.conns.get(&server_id) {
                    let session = c.session.clone();
                    self.audit("plugin-exec", &c.server.name, &format!("{pid}: {command}"));
                    self.rt.spawn(async move {
                        let m = match session.exec(&command, 30).await {
                            Ok(o) => ok(serde_json::json!({ "stdout": o.stdout, "stderr": o.stderr, "code": o.code })),
                            Err(e) => err(e.to_string()),
                        };
                        let _ = reply.send(m);
                    });
                    return;
                } else { err("server is not connected") }
            }
            PluginRequest::SftpList { server_id, path } => {
                if let Some(c) = self.conns.get(&server_id) {
                    let session = c.session.clone();
                    self.rt.spawn(async move {
                        let m = match async { let f = session.open_sftp().await?; sftp::list(&f, &path).await }.await {
                            Ok(v) => ok(serde_json::Value::Array(v.iter().map(|e| serde_json::json!({ "name": e.name, "is_dir": e.is_dir, "size": e.size })).collect())),
                            Err(e) => err(e.to_string()),
                        };
                        let _ = reply.send(m);
                    });
                    return;
                } else { err("server is not connected") }
            }
            PluginRequest::ListThemes => ok(serde_json::json!({
                "themes": self.themes.iter().map(|t| t.name.clone()).collect::<Vec<_>>(),
                "current": self.config.theme,
            })),
            PluginRequest::ShowText { title, text } => {
                let title = clean(&format!("[{pid}] {title}"), 100);
                if self.text_queue.len() >= 5 {
                    err("too many windows are waiting")
                } else {
                    // The plugin is answered when the user closes its window.
                    self.text_queue.push_back((title, clean(&text, 100_000), reply));
                    self.flush_dialog_reply();
                    self.dirty = true;
                    return;
                }
            }
            PluginRequest::Expose { name } => { self.plugin_ui.exposed.push((pid, name)); ok(true.into()) }
            PluginRequest::Call { plugin, name, args } => match self.plugin_handles.get(&plugin) {
                Some(h) if self.plugin_ui.exposed.iter().any(|e| e.0 == plugin && e.1 == name) => {
                    h.send_direct("call", serde_json::json!({ "from": pid, "name": name, "args": args }));
                    ok(serde_json::json!({ "delivered": true }))
                }
                Some(_) => err("that function is not exposed"),
                None => err("plugin not running"),
            },
            PluginRequest::Hello { .. } => err("already greeted"),
            other => {
                self.plugin_api_ext(pid, other, reply);
                return;
            }
        };
        let _ = reply.send(msg);
    }

    pub fn plugins_key(&mut self, k: KeyEvent) {
        if k.code == KeyCode::Char('c') {
            self.plugin_view_catalog = !self.plugin_view_catalog;
            if self.plugin_view_catalog && self.offers.is_empty() {
                self.catalog_refresh();
            }
            return;
        }
        if self.plugin_view_catalog {
            self.catalog_key(k);
            return;
        }
        if k.code == KeyCode::Char('A') {
            self.modal = Modal::Confirm {
                text: "Enable ALL built-in plugins with ALL the permissions they request (including running read-only commands on your servers)?\nThey ship with Tersh and run inside its executable. Press y to confirm.".into(),
                action: ConfirmAction::EnableBundled,
            };
            return;
        }
        let list = self.plugin_cache.clone();
        let Some(p) = list.get(self.plugin_sel).cloned() else {
            return;
        };
        if k.code == KeyCode::Char('u') {
            self.show_usage(&p.manifest.id);
            return;
        }
        match k.code {
            KeyCode::Enter => {
                if p.enabled {
                    self.disable_plugin(&p.manifest.id);
                } else if let Some(problem) = &p.problem {
                    self.notify(problem.clone(), true);
                } else {
                    let perms = p
                        .manifest
                        .permissions
                        .iter()
                        .map(|x| (*x, !x.is_sensitive()))
                        .collect();
                    self.modal = Modal::PluginPerms {
                        id: p.manifest.id.clone(),
                        perms,
                        sel: 0,
                    };
                }
            }
            KeyCode::Char('x') => {
                self.modal = Modal::Confirm {
                    text: format!("Uninstall plugin '{}'? Press y to confirm.", p.manifest.id),
                    action: ConfirmAction::UninstallPlugin(p.manifest.id.clone()),
                }
            }
            KeyCode::Char('r') => {
                if p.enabled {
                    self.enable_plugin(&p.manifest.id, p.grants.0.iter().copied().collect());
                }
            }
            KeyCode::Char('i') => {
                self.modal = Modal::Prompt {
                    title: "Plugin archive (.tar.gz) to install".into(),
                    input: String::new(),
                    kind: PromptKind::InstallPluginArchive,
                }
            }
            _ => {}
        }
    }

    fn catalog_key(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Char('r') => self.catalog_refresh(),
            KeyCode::Enter => {
                let Some(o) = self.offers.get(self.offer_sel).cloned() else {
                    return;
                };
                if !o.compatible {
                    self.notify("incompatible with this Tersh version", true);
                    return;
                }
                let (tx, i) = (self.tx(), self.offer_sel);
                self.notify("downloading preview...", false);
                self.rt.spawn_blocking(move || {
                    let _ = tx.send(Ev::PreviewReady(
                        i,
                        tersh_net::preview(&o.entry).map_err(|e| e.to_string()),
                    ));
                });
            }
            KeyCode::Char('x') => {
                let Some(o) = self.offers.get(self.offer_sel).cloned() else {
                    return;
                };
                match o.entry.kind {
                    Kind::Theme => {
                        match tersh_net::uninstall_theme(&o.entry.id, &self.paths.themes_dir()) {
                            Ok(()) => {
                                self.reload_themes();
                                self.notify("theme removed", false);
                                self.catalog_refresh();
                            }
                            Err(e) => self.notify(e.to_string(), true),
                        }
                    }
                    Kind::Plugin => {
                        self.modal = Modal::Confirm {
                            text: format!("Uninstall plugin '{}'?", o.entry.id),
                            action: ConfirmAction::UninstallPlugin(o.entry.id),
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub fn catalog_refresh(&mut self) {
        if self.catalog_loading {
            return;
        }
        self.catalog_loading = true;
        let sources = self.config.repositories.clone();
        let mut installed: Vec<(Kind, String, String)> = self
            .plugins
            .list()
            .into_iter()
            .map(|p| (Kind::Plugin, p.manifest.id, p.manifest.version))
            .collect();
        installed.extend(
            tersh_net::installed_themes(&self.paths.themes_dir())
                .into_iter()
                .map(|(id, v)| (Kind::Theme, id, v)),
        );
        let tx = self.tx();
        self.rt.spawn_blocking(move || {
            let (o, e) = tersh_net::browse(&sources, VERSION, &installed);
            let _ = tx.send(Ev::Catalog(o, e));
        });
    }

    pub fn catalog_install(&mut self, i: usize) {
        let Some(o) = self.offers.get(i).cloned() else {
            return;
        };
        let (themes_dir, tx) = (self.paths.themes_dir(), self.tx());
        let plugins_dir = self.paths.plugins_dir();
        self.notify(format!("installing {}...", o.entry.name), false);
        self.rt.spawn_blocking(move || {
            let res = match o.entry.kind {
                Kind::Theme => tersh_net::install_theme(&o.entry, &themes_dir, VERSION)
                    .map(|_| format!("theme '{}' installed", o.entry.name)),
                Kind::Plugin => tersh_plugin::Store::new(&plugins_dir)
                    .map_err(tersh_net::Error::from)
                    .and_then(|s| tersh_net::install_plugin(&o.entry, &s))
                    .map(|m| {
                        format!(
                            "plugin '{}' installed, enable it in the Plugins screen",
                            m.id
                        )
                    }),
            };
            let _ = tx.send(Ev::CatalogDone(res.map_err(|e| e.to_string())));
        });
    }
}
