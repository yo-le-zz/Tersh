//! Settings screen, command palette and system notifications.

use crate::app::{App, ConfirmAction, Modal, PalAction, PromptKind, Screen};
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use tersh_core::alerts::Metric;
use tersh_core::keybindings::ACTIONS;
use tersh_core::tpm;

#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    Theme,
    Mouse,
    Notifications,
    SystemNotifications,
    GraphPoints,
    Keystore,
    Tpm,
    Alert(usize),
    Repo(usize),
    AddRepo,
    Key(&'static str),
    PluginKey(String),
    AgentDir,
}

pub fn rows(app: &App) -> Vec<Row> {
    let mut v = vec![
        Row::Theme,
        Row::Mouse,
        Row::Notifications,
        Row::SystemNotifications,
        Row::GraphPoints,
        Row::Keystore,
        Row::Tpm,
    ];
    v.extend((0..app.config.alerts.len()).map(Row::Alert));
    v.extend((0..app.config.repositories.len()).map(Row::Repo));
    v.push(Row::AddRepo);
    v.extend(ACTIONS.iter().map(|(n, _, _)| Row::Key(n)));
    v.push(Row::AgentDir);
    v.extend(app.plugin_ui.actions.iter().map(|a| Row::PluginKey(a.id())));
    v
}

fn onoff(b: bool) -> &'static str {
    if b {
        "on"
    } else {
        "off"
    }
}

pub fn label(app: &App, r: &Row) -> String {
    let c = &app.config;
    match r {
        Row::Theme => format!("Theme: {}  (←/→ to change)", c.theme),
        Row::Mouse => format!("Mouse support: {}  (restart to apply)", onoff(c.mouse)),
        Row::Notifications => format!("In-app notifications: {}", onoff(c.notifications)),
        Row::SystemNotifications => format!(
            "System notifications for alerts and errors: {}",
            onoff(c.system_notifications)
        ),
        Row::GraphPoints => format!("Graph history points: {}  (+/-)", c.graph_history_points),
        Row::Keystore => format!(
            "Remember vault passphrase in the OS keystore: {}",
            onoff(c.keystore)
        ),
        Row::Tpm => format!(
            "Protect vault passphrase with the TPM: {}  [{}]",
            onoff(c.tpm),
            tpm::detect().describe()
        ),
        Row::Alert(i) => {
            let a = &c.alerts[*i];
            format!(
                "Alert {:?} >= {:.0}  (+/-, x remove)",
                a.metric, a.threshold
            )
        }
        Row::Repo(i) => {
            let r = &c.repositories[*i];
            format!(
                "Repository: {}  {}  (x remove)",
                r.name,
                if r.official {
                    "[official]"
                } else {
                    "[UNVERIFIED]"
                }
            )
        }
        Row::AddRepo => "+ Add a community repository...".into(),
        Row::Key(a) => {
            let spec = c.keybindings.get(*a).cloned().unwrap_or_else(|| {
                ACTIONS
                    .iter()
                    .find(|x| x.0 == *a)
                    .map(|x| x.1.to_string())
                    .unwrap_or_default()
            });
            format!("Key '{a}': {spec}  (Enter to rebind)")
        }
        Row::PluginKey(id) => {
            let key = app
                .plugin_ui
                .actions
                .iter()
                .find(|a| &a.id() == id)
                .and_then(|a| app.action_key(a));
            format!(
                "Plugin key '{id}': {}  (Enter to rebind, empty resets)",
                key.as_deref().unwrap_or("none")
            )
        }
        Row::AgentDir => format!(
            "Agent binaries folder: {}",
            c.agent_dir.clone().unwrap_or_else(|| "(not set)".into())
        ),
    }
}

impl App {
    pub fn settings_key(&mut self, k: KeyEvent) {
        let rows = rows(self);
        let Some(row) = rows.get(self.settings_sel).cloned() else {
            return;
        };
        let delta: i32 = match k.code {
            KeyCode::Right | KeyCode::Char('+') | KeyCode::Char('=') => 1,
            KeyCode::Left | KeyCode::Char('-') => -1,
            _ => 0,
        };
        let toggle = matches!(k.code, KeyCode::Enter | KeyCode::Char(' '));
        match row {
            Row::Theme if delta != 0 || toggle => {
                let n = self.themes.len() as i32;
                let cur = self
                    .themes
                    .iter()
                    .position(|t| t.name == self.config.theme)
                    .unwrap_or(0) as i32;
                let next = (cur + if delta == 0 { 1 } else { delta }).rem_euclid(n) as usize;
                self.config.theme = self.themes[next].name.clone();
                self.theme_sel = next;
            }
            Row::Mouse if toggle => self.config.mouse = !self.config.mouse,
            Row::Notifications if toggle => self.config.notifications = !self.config.notifications,
            Row::SystemNotifications if toggle => {
                self.config.system_notifications = !self.config.system_notifications
            }
            Row::GraphPoints if delta != 0 => {
                self.config.graph_history_points =
                    (self.config.graph_history_points as i32 + delta * 10).clamp(10, 3600) as usize
            }
            Row::Keystore if toggle => {
                if !self.config.keystore {
                    // Only enable it when the keystore really persists secrets.
                    if let Err(e) = tersh_core::keystore::probe() {
                        self.notify(e.to_string(), true);
                        return;
                    }
                }
                self.config.keystore = !self.config.keystore;
            }
            Row::Tpm if toggle => {
                if !self.config.tpm && !tpm::detect().usable() {
                    self.notify(tpm::detect().describe(), true);
                    return;
                }
                self.config.tpm = !self.config.tpm;
            }
            Row::Alert(i) if delta != 0 => {
                let a = &mut self.config.alerts[i];
                a.threshold = (a.threshold + delta as f64 * 5.0).clamp(
                    1.0,
                    if a.metric == Metric::Temperature {
                        150.0
                    } else {
                        100.0
                    },
                );
            }
            Row::Alert(i) if k.code == KeyCode::Char('x') => {
                self.config.alerts.remove(i);
            }
            Row::Repo(i) if k.code == KeyCode::Char('x') => {
                if self.config.repositories[i].official {
                    self.notify("the official repository cannot be removed", true);
                    return;
                }
                self.modal = Modal::Confirm {
                    text: "Remove this repository? Press y to confirm.".into(),
                    action: ConfirmAction::RemoveRepo(i),
                };
                return;
            }
            Row::AddRepo if toggle => {
                self.modal = Modal::Prompt {
                    title: "Repository index URL (https)".into(),
                    input: String::new(),
                    kind: PromptKind::AddRepo,
                };
                return;
            }
            Row::Key(a) if toggle => {
                self.modal = Modal::Prompt {
                    title: format!("New key for '{a}' (e.g. ctrl+q, f9, x)"),
                    input: String::new(),
                    kind: PromptKind::Rebind(a.to_string()),
                };
                return;
            }
            Row::PluginKey(id) if toggle => {
                self.modal = Modal::Prompt {
                    title: format!("New key for '{id}' (e.g. ctrl+g, f11)"),
                    input: String::new(),
                    kind: PromptKind::Rebind(id),
                };
                return;
            }
            Row::AgentDir if toggle => {
                self.modal = Modal::Prompt {
                    title: "Folder with tersh-agent-linux-<arch> binaries".into(),
                    input: self.config.agent_dir.clone().unwrap_or_default(),
                    kind: PromptKind::AgentDir,
                };
                return;
            }
            _ => return,
        }
        self.save_config();
    }
}

/// (label, action) pairs matching `q`, in display order.
/// "prefix: words" keeps the entries starting with the prefix that contain the words.
fn matches_query(label: &str, q: &str) -> bool {
    match q.split_once("]:") {
        Some((prefix, rest)) => label.starts_with(prefix) && label.contains(rest.trim()),
        None => label.contains(q),
    }
}

pub fn palette_items(app: &App, q: &str) -> Vec<(String, PalAction)> {
    let mut all: Vec<(String, PalAction)> = Vec::new();
    for s in Screen::ALL {
        all.push((format!("Go to {}", s.title()), PalAction::Goto(s)));
    }
    all.push(("Add a server".into(), PalAction::AddServer));
    all.push(("Import ~/.ssh/config".into(), PalAction::Import));
    all.push(("Recent connections".into(), PalAction::History));
    all.push(("Workspaces".into(), PalAction::Workspaces));
    all.push(("Help".into(), PalAction::Help));
    all.extend(App::tool_entries());
    all.push(("Quit".into(), PalAction::Quit));
    all.push((
        "Unlock vault (needed by plugins that store data)".into(),
        PalAction::UnlockVault,
    ));
    all.push((
        "Discover Tersh agents on the network".into(),
        PalAction::Discover,
    ));
    all.push(("Theme maker (live preview)".into(), PalAction::ThemeMaker));
    for (i, (title, _)) in crate::docs::TOPICS.iter().enumerate() {
        all.push((format!("Docs: {title}"), PalAction::Doc(i)));
    }
    for c in app.conns.values() {
        all.push((
            format!("Disconnect: {}", c.server.name),
            PalAction::Disconnect(c.server.id.clone()),
        ));
    }
    for s in &app.inventory.servers {
        all.push((
            format!("Connect: {} ({})", s.name, s.address()),
            PalAction::Connect(s.id.clone()),
        ));
    }
    for (i, _) in crate::admin::TAB_COUNT
        .checked_sub(0)
        .into_iter()
        .flat_map(|n| (0..n).map(|i| (i, ())))
    {
        all.push((
            format!("Admin: {}", crate::admin::tab_title(i)),
            PalAction::AdminTab(i),
        ));
    }
    for (p, n, t) in &app.plugin_ui.commands {
        all.push((
            format!("Plugin {p}: {t}"),
            PalAction::PluginCommand(p.clone(), n.clone()),
        ));
    }
    for (p, n, t) in &app.plugin_ui.sftp_actions {
        all.push((
            format!("SFTP: {t} ({p})"),
            PalAction::SftpAction(p.clone(), n.clone()),
        ));
    }
    let q = q.to_lowercase();
    for a in &app.plugin_ui.actions {
        let run = || PalAction::PluginAction(a.plugin.clone(), a.name.clone());
        if a.is_in("palette") {
            all.push((format!("Plugin {}: {}", a.plugin, a.title), run()));
        }
        // Screen menus ("Action [screen]:") stay out of the general list.
        if q.starts_with("action [") {
            let place = app.screen.slug();
            if a.is_in(place) || a.is_in("statusbar") {
                all.push((
                    format!("Action [{place}]: {} ({})", a.title, a.plugin),
                    run(),
                ));
            }
        }
    }
    all.into_iter()
        .filter(|(l, _)| matches_query(&l.to_lowercase(), &q))
        .take(14)
        .collect()
}

/// Best-effort desktop notification; failures are ignored on purpose.
pub fn system_notify(title: &str, body: &str) {
    let body: String = body.chars().filter(|c| !c.is_control()).take(200).collect();
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("notify-send")
            .arg(title)
            .arg(&body)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let _ = std::process::Command::new("osascript")
            .arg("-e")
            .arg(format!(
                "display notification \"{}\" with title \"{}\"",
                esc(&body),
                esc(title)
            ))
            .spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let esc = |s: &str| s.replace('\'', "''");
        let script = format!("Add-Type -AssemblyName System.Windows.Forms; $n = New-Object System.Windows.Forms.NotifyIcon; $n.Icon = [System.Drawing.SystemIcons]::Information; $n.Visible = $true; $n.ShowBalloonTip(5000, '{}', '{}', 'Info'); Start-Sleep -Seconds 6; $n.Dispose()", esc(title), esc(&body));
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .spawn();
    }
    let _ = (title, body);
}
