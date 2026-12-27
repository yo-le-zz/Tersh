//! Admin screen: remote administration modules, guided/free shell and the
//! optional agent lifecycle. Everything goes through the existing SSH session.

use crate::app::{App, ConfirmAction, Ev, Modal, PromptKind};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tersh_core::admin::{self, Action, Caps, Module, Table};
use tersh_core::agent::{self, Sample};
use tersh_core::metrics;
use tersh_ssh::sftp;

pub const TAB_SHELL: usize = Module::ALL.len();
pub const TAB_AGENT: usize = Module::ALL.len() + 1;
pub const TAB_COUNT: usize = Module::ALL.len() + 2;

pub fn tab_title(i: usize) -> &'static str {
    if i < Module::ALL.len() {
        Module::ALL[i].title()
    } else if i == TAB_SHELL {
        "Shell"
    } else {
        "Agent"
    }
}

#[derive(Default)]
pub struct AdminState {
    pub tab: usize,
    pub caps: HashMap<String, Caps>,
    pub table: Option<(String, Module, Result<Table, String>)>,
    pub sel: usize,
    pub filter: String,
    pub output_title: String,
    pub output: Vec<String>,
    pub input: String,
    pub shell_hist: Vec<String>,
    pub hist_idx: Option<usize>,
    pub guided_idx: usize,
    pub tool_idx: usize,
    pub agent_text: HashMap<String, String>,
}

/// Finds the agent binary matching the remote architecture.
pub fn find_agent_binary(arch: &str, dir: Option<&str>, exe_dir: Option<&Path>) -> Option<PathBuf> {
    let name = format!("tersh-agent-linux-{arch}");
    dir.map(PathBuf::from)
        .into_iter()
        .chain(exe_dir.map(Path::to_path_buf))
        .map(|d| d.join(&name))
        .find(|p| p.is_file())
}

fn limit_lines(text: &str) -> Vec<String> {
    text.lines()
        .take(300)
        .map(|l| l.chars().take(400).collect())
        .collect()
}

impl App {
    pub fn admin_rows(&self) -> usize {
        match &self.admin.table {
            Some((id, m, Ok(t)))
                if self.active.as_ref() == Some(id)
                    && self.admin.tab < Module::ALL.len()
                    && Module::ALL[self.admin.tab] == *m =>
            {
                self.filtered_rows(t).len()
            }
            _ => 0,
        }
    }

    pub fn filtered_rows<'a>(&self, t: &'a Table) -> Vec<&'a Vec<String>> {
        let f = self.admin.filter.to_lowercase();
        t.rows
            .iter()
            .filter(|r| f.is_empty() || r.iter().any(|c| c.to_lowercase().contains(&f)))
            .collect()
    }

    pub fn admin_enter(&mut self) {
        let Some(id) = self.active.clone() else {
            return;
        };
        if !self.conns.contains_key(&id) {
            return;
        }
        if !self.admin.caps.contains_key(&id) {
            self.exec_bg(&id, admin::CAPS_COMMAND.into(), 10, {
                let id = id.clone();
                move |r| match r {
                    Ok(o) => Ev::AdminCaps(id, admin::parse_caps(&o.stdout)),
                    Err(e) => Ev::Notice(format!("capability detection failed: {e}"), true),
                }
            });
        } else {
            self.admin_load();
        }
    }

    pub fn admin_load(&mut self) {
        let Some(id) = self.active.clone() else {
            return;
        };
        let tab = self.admin.tab;
        if tab == TAB_AGENT {
            self.agent_refresh(&id);
            return;
        }
        if tab >= Module::ALL.len() {
            return;
        }
        let m = Module::ALL[tab];
        let caps = self.admin.caps.get(&id).cloned().unwrap_or_default();
        match admin::list_command(m, &caps) {
            Err(e) => {
                self.admin.table = Some((id, m, Err(e.to_string())));
            }
            Ok(cmd) => {
                self.admin.sel = 0;
                let id2 = id.clone();
                self.exec_bg(&id, cmd, 20, move |r| match r {
                    Ok(o) => {
                        let text = if o.stderr.is_empty() {
                            o.stdout
                        } else {
                            format!("{}{}", o.stdout, o.stderr)
                        };
                        let mut t = admin::parse(m, &text);
                        // Nothing parsed but something was printed: show it, it is usually the reason (permissions, no bus...).
                        if t.rows.is_empty() && !text.trim().is_empty() {
                            t = Table {
                                headers: vec!["output".into()],
                                rows: text.lines().map(|l| vec![l.to_string()]).collect(),
                            };
                        }
                        Ev::AdminTable(id2, m, Ok(t))
                    }
                    Err(e) => Ev::AdminTable(id2, m, Err(e.to_string())),
                });
            }
        }
    }

    pub fn admin_table(&mut self, id: String, m: Module, t: Result<Table, String>) {
        if self.active.as_ref() == Some(&id) {
            self.admin.table = Some((id, m, t));
        }
    }

    pub fn admin_output(&mut self, id: String, title: String, text: String) {
        if self.active.as_ref() == Some(&id) {
            self.admin.output_title = title;
            self.admin.output = limit_lines(&text);
        }
        if self.admin.tab != TAB_SHELL && self.admin.tab != TAB_AGENT {
            self.admin_load();
        }
        if self.admin.tab == TAB_AGENT {
            // The agent may just have been installed or started.
            if self.conns.get(&id).is_some_and(|c| !c.agent) {
                self.agent_probe(&id);
            }
            self.agent_refresh(&id);
        }
    }

    pub fn admin_captures_input(&self, k: &KeyEvent) -> bool {
        if self.admin.tab != TAB_SHELL {
            return false;
        }
        if k.modifiers.contains(KeyModifiers::CONTROL) {
            return matches!(
                k.code,
                KeyCode::Char('g') | KeyCode::Char('t') | KeyCode::Char('u')
            );
        }
        !matches!(k.code, KeyCode::F(_))
    }

    fn selected_row(&self) -> Option<Vec<String>> {
        let (_, _, Ok(t)) = self.admin.table.as_ref()? else {
            return None;
        };
        self.filtered_rows(t)
            .get(self.admin.sel)
            .map(|r| (*r).clone())
    }

    pub fn admin_key(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::PageDown => {
                self.admin.tab = (self.admin.tab + 1) % TAB_COUNT;
                self.admin.filter.clear();
                self.admin_load();
                return;
            }
            KeyCode::PageUp => {
                self.admin.tab = (self.admin.tab + TAB_COUNT - 1) % TAB_COUNT;
                self.admin.filter.clear();
                self.admin_load();
                return;
            }
            _ => {}
        }
        let Some(id) = self.active.clone() else {
            self.notify("connect to a server first, then press m on it", true);
            return;
        };
        if self.admin.tab == TAB_SHELL {
            self.shell_key(&id, k);
            return;
        }
        if self.admin.tab == TAB_AGENT {
            self.agent_key(&id, k);
            return;
        }
        let m = Module::ALL[self.admin.tab];
        let row = self.selected_row();
        let name = |r: &Vec<String>, i: usize| r.get(i).cloned().unwrap_or_default();
        let action = match (m, k.code, &row) {
            (_, KeyCode::Char('['), _) => {
                self.admin.tab = (self.admin.tab + TAB_COUNT - 1) % TAB_COUNT;
                self.admin_load();
                None
            }
            (_, KeyCode::Char(']'), _) => {
                self.admin.tab = (self.admin.tab + 1) % TAB_COUNT;
                self.admin_load();
                None
            }
            (_, KeyCode::Char('r'), _) => {
                self.admin_load();
                None
            }
            (_, KeyCode::Char('/'), _) => {
                self.modal = Modal::Prompt {
                    title: "Filter rows (empty clears)".into(),
                    input: self.admin.filter.clone(),
                    kind: PromptKind::AdminFilter,
                };
                None
            }
            (_, KeyCode::Esc, _) => {
                self.admin.filter.clear();
                None
            }
            (Module::Services, KeyCode::Char('s'), Some(r)) => {
                Some(Action::ServiceStart(name(r, 0)))
            }
            (Module::Services, KeyCode::Char('x'), Some(r)) => {
                Some(Action::ServiceStop(name(r, 0)))
            }
            (Module::Services, KeyCode::Char('R'), Some(r)) => {
                Some(Action::ServiceRestart(name(r, 0)))
            }
            (Module::Services, KeyCode::Char('e'), Some(r)) => {
                Some(Action::ServiceEnable(name(r, 0)))
            }
            (Module::Services, KeyCode::Char('D'), Some(r)) => {
                Some(Action::ServiceDisable(name(r, 0)))
            }
            (Module::Processes, KeyCode::Char('K'), Some(r)) => {
                name(r, 0).parse().ok().map(Action::Kill)
            }
            (Module::Docker, KeyCode::Char('s'), Some(r)) => Some(Action::DockerStart(name(r, 1))),
            (Module::Docker, KeyCode::Char('x'), Some(r)) => Some(Action::DockerStop(name(r, 1))),
            (Module::Docker, KeyCode::Char('R'), Some(r)) => {
                Some(Action::DockerRestart(name(r, 1)))
            }
            (Module::Docker, KeyCode::Char('D'), Some(r)) => Some(Action::DockerRemove(name(r, 1))),
            _ => None,
        };
        if let Some(a) = action {
            let caps = self.admin.caps.get(&id).cloned().unwrap_or_default();
            match admin::plan(&a, &caps) {
                Ok(p) => {
                    self.modal = Modal::Confirm {
                        text: format!("Run on the server: {}\nPress y to confirm.", p.description),
                        action: ConfirmAction::Admin(id, p),
                    }
                }
                Err(e) => self.notify(e.to_string(), true),
            }
        }
    }

    pub fn admin_run_planned(&mut self, id: &str, p: admin::Planned) {
        let (title, id2) = (p.description.clone(), id.to_string());
        self.audit("exec", &self.server_name(id), &p.command);
        self.exec_bg(id, p.command, 30, move |r| match r {
            Ok(o) => Ev::AdminOutput(
                id2,
                title,
                format!(
                    "{}{}\n(exit {})",
                    o.stdout,
                    o.stderr,
                    o.code.map(|c| c.to_string()).unwrap_or_else(|| "?".into())
                ),
            ),
            Err(e) => Ev::Notice(format!("{title}: {e}"), true),
        });
    }

    pub fn admin_run_free(&mut self, id: &str, cmd: String) {
        if self.admin.shell_hist.last() != Some(&cmd) {
            self.admin.shell_hist.push(cmd.clone());
        }
        self.admin.hist_idx = None;
        let (title, id2) = (format!("$ {cmd}"), id.to_string());
        self.audit("exec", &self.server_name(id), &cmd);
        self.exec_bg(id, cmd, 60, move |r| match r {
            Ok(o) => Ev::AdminOutput(
                id2,
                title,
                format!(
                    "{}{}\n(exit {})",
                    o.stdout,
                    o.stderr,
                    o.code.map(|c| c.to_string()).unwrap_or_else(|| "?".into())
                ),
            ),
            Err(e) => Ev::Notice(format!("{title}: {e}"), true),
        });
    }

    fn shell_key(&mut self, id: &str, k: KeyEvent) {
        let tools: Vec<(String, String)> = self
            .plugin_ui
            .admin_tools
            .iter()
            .map(|(_, _, title, cmd)| (title.clone(), cmd.clone()))
            .collect();
        match k.code {
            KeyCode::Char('g') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                let (title, cmd) = admin::GUIDED[self.admin.guided_idx % admin::GUIDED.len()];
                self.admin.input = cmd.to_string();
                self.admin.output_title = format!("guided: {title}");
                self.admin.guided_idx += 1;
            }
            KeyCode::Char('t') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                if tools.is_empty() {
                    self.notify("no plugin tools installed", false);
                    return;
                }
                let (title, cmd) = tools[self.admin.tool_idx % tools.len()].clone();
                self.admin.input = cmd;
                self.admin.output_title = format!("plugin tool: {title}");
                self.admin.tool_idx += 1;
            }
            KeyCode::Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                self.admin.input.clear()
            }
            KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => {
                self.admin.input.push(c)
            }
            KeyCode::Backspace => {
                self.admin.input.pop();
            }
            KeyCode::Esc => self.admin.input.clear(),
            KeyCode::Up => {
                let n = self.admin.shell_hist.len();
                if n > 0 {
                    let i = self
                        .admin
                        .hist_idx
                        .map(|i| i.saturating_sub(1))
                        .unwrap_or(n - 1);
                    self.admin.hist_idx = Some(i);
                    self.admin.input = self.admin.shell_hist[i].clone();
                }
            }
            KeyCode::Down => {
                if let Some(i) = self.admin.hist_idx {
                    if i + 1 < self.admin.shell_hist.len() {
                        self.admin.hist_idx = Some(i + 1);
                        self.admin.input = self.admin.shell_hist[i + 1].clone();
                    } else {
                        self.admin.hist_idx = None;
                        self.admin.input.clear();
                    }
                }
            }
            KeyCode::Enter => {
                let cmd = self.admin.input.trim().to_string();
                if cmd.is_empty() {
                    return;
                }
                self.admin.input.clear();
                if admin::is_dangerous(&cmd) {
                    self.modal = Modal::Confirm { text: format!("This command looks destructive or privileged:\n  {cmd}\nPress y to run it."), action: ConfirmAction::FreeCommand(id.to_string(), cmd) };
                } else {
                    self.admin_run_free(id, cmd);
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------------ agent

    fn sudo_prefix(&mut self, id: &str) -> Option<&'static str> {
        let caps = self.admin.caps.get(id)?;
        if caps.is_root {
            Some("")
        } else if caps.has("sudo") {
            Some("sudo -n ")
        } else {
            None
        }
    }

    fn agent_key(&mut self, id: &str, k: KeyEvent) {
        let id = id.to_string();
        let sudo = self.sudo_prefix(&id);
        let ask = |app: &mut App, text: &str, cmd: Option<String>| match cmd {
            Some(c) => {
                app.modal = Modal::Confirm {
                    text: format!("{text}\nPress y to confirm."),
                    action: ConfirmAction::AgentCommand(id.clone(), c),
                }
            }
            None => app.notify("this needs root or passwordless sudo on the server", true),
        };
        match k.code {
            KeyCode::Char('r') => self.agent_refresh(&id),
            KeyCode::Char('d') => ask(
                self,
                "Download and install the agent ON THE SERVER with one command (the server needs internet access)",
                sudo.map(agent::cmd_install_oneliner),
            ),
            KeyCode::Char('D') => ask(
                self,
                "Download and install the agent on the server, discoverable on the LAN (answers UDP 47474 from private addresses)",
                sudo.map(|s| agent::cmd_install_oneliner_with(s, "--discoverable")),
            ),
            KeyCode::Char('i') => {
                if !self.admin.caps.get(&id).is_some_and(|c| c.has("systemctl")) {
                    self.notify("automatic installation needs systemd; see docs/agent.md for the manual install", true);
                    return;
                }
                if sudo.is_none() {
                    self.notify(
                        "installation needs root or passwordless sudo on the server",
                        true,
                    );
                    return;
                }
                self.modal = Modal::Confirm {
                    text: "Install the Tersh agent on this server (binary + systemd service)?"
                        .into(),
                    action: ConfirmAction::AgentInstall(id.clone()),
                };
            }
            KeyCode::Char('s') => ask(self, "Start the agent service", sudo.map(agent::cmd_start)),
            KeyCode::Char('x') => ask(self, "Stop the agent service", sudo.map(agent::cmd_stop)),
            KeyCode::Char('R') => ask(
                self,
                "Restart the agent service",
                sudo.map(agent::cmd_restart),
            ),
            KeyCode::Char('u') => ask(
                self,
                "UNINSTALL the agent (service and binary)",
                sudo.map(agent::cmd_uninstall),
            ),
            _ => {}
        }
    }

    pub fn agent_refresh(&mut self, id: &str) {
        let id2 = id.to_string();
        self.exec_bg(
            id,
            format!(
                "{}; echo; echo 'service:'; {}",
                agent::cmd_status(),
                agent::cmd_is_active()
            ),
            10,
            move |r| match r {
                Ok(o) => Ev::AgentInfo(id2, format!("{}{}", o.stdout, o.stderr)),
                Err(e) => Ev::AgentInfo(id2, e.to_string()),
            },
        );
    }

    pub fn agent_run(&mut self, id: &str, cmd: String) {
        let (id2, title) = (id.to_string(), "agent".to_string());
        self.audit("exec", &self.server_name(id), &cmd);
        self.exec_bg(id, cmd, 30, move |r| match r {
            Ok(o) => Ev::AdminOutput(id2, title, format!("{}{}", o.stdout, o.stderr)),
            Err(e) => Ev::Notice(format!("agent: {e}"), true),
        });
    }

    /// On connect: if an agent answers, pre-fill the graphs with its history.
    pub fn agent_probe(&mut self, id: &str) {
        let Some(c) = self.conns.get(id) else { return };
        let (session, tx, id) = (c.session.clone(), self.tx(), id.to_string());
        self.rt.spawn(async move {
            let Ok(st) = session.exec(&agent::cmd_status(), 5).await else {
                return;
            };
            if serde_json::from_str::<agent::Status>(st.stdout.trim()).is_err() {
                return;
            }
            if let Ok(q) = session.exec(&agent::cmd_query(120), 10).await {
                let samples = agent::parse_samples(&q.stdout);
                if !samples.is_empty() {
                    let _ = tx.send(Ev::AgentSamples(id, samples));
                }
            }
        });
    }

    pub fn on_agent_samples(&mut self, id: String, samples: Vec<Sample>) {
        let Some(c) = self.conns.get_mut(&id) else {
            return;
        };
        c.agent = true;
        let cap = self.config.graph_history_points;
        let mut hist = metrics::History::new(cap);
        for w in samples.windows(2) {
            let dt = w[1].t.saturating_sub(w[0].t) as f64;
            hist.push(&metrics::derive(Some(&w[0].snap), &w[1].snap, dt));
        }
        // Agent history goes first, live samples continue after it.
        for v in c.live.history.cpu.iter() {
            hist.cpu.push_back(*v);
        }
        for v in c.live.history.mem.iter() {
            hist.mem.push_back(*v);
        }
        while hist.cpu.len() > cap {
            hist.cpu.pop_front();
        }
        while hist.mem.len() > cap {
            hist.mem.pop_front();
        }
        c.live.history = hist;
        let n = samples.len();
        self.notify(format!("agent history loaded ({n} samples)"), false);
        // From now on poll the agent: one cheap call returns the detailed sample.
        let info = self
            .conns
            .get(&id)
            .map(|c| (c.session.clone(), c.server.refresh_secs));
        if let Some((session, refresh)) = info {
            let task = self.spawn_metrics(&id, session, refresh, true);
            if let Some(c) = self.conns.get_mut(&id) {
                c.live.task.abort();
                c.live.task = task;
            }
        }
    }

    pub fn agent_install(&mut self, id: &str) {
        let Some(sudo) = self.sudo_prefix(id) else {
            self.notify("needs root or passwordless sudo", true);
            return;
        };
        let Some(c) = self.conns.get(id) else { return };
        let (session, tx, id) = (c.session.clone(), self.tx(), id.to_string());
        let dir = self.config.agent_dir.clone();
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        self.notify("installing the agent...", false);
        self.rt.spawn(async move {
            let res: Result<String, String> = async {
                let m = session.exec("uname -m", 5).await.map_err(|e| e.to_string())?;
                let arch = agent::arch_of(&m.stdout).ok_or_else(|| format!("unsupported architecture '{}'", m.stdout.trim()))?;
                let bin = find_agent_binary(arch, dir.as_deref(), exe_dir.as_deref()).ok_or_else(|| format!(
                    "no agent binary for linux/{arch}: put tersh-agent-linux-{arch} in the agent folder (Settings) or next to tersh"))?;
                let tmp = format!("/tmp/tersh-agent-{}", tersh_core::model::new_id());
                let unit_local = std::env::temp_dir().join(format!("tersh-unit-{}", tersh_core::model::new_id()));
                std::fs::write(&unit_local, agent::unit_file()).map_err(|e| e.to_string())?;
                let f = session.open_sftp().await.map_err(|e| e.to_string())?;
                sftp::upload(&f, &bin, &tmp, |_, _| {}).await.map_err(|e| e.to_string())?;
                sftp::upload(&f, &unit_local, &format!("{tmp}.service"), |_, _| {}).await.map_err(|e| e.to_string())?;
                let _ = std::fs::remove_file(&unit_local);
                let cmd = format!(
                    "{s}install -m 755 {tmp} {bin} && {s}install -m 644 {tmp}.service {unit}; rm -f {tmp} {tmp}.service; {enable}",
                    s = sudo, bin = agent::BIN_PATH, unit = agent::UNIT_PATH, enable = agent::cmd_enable(sudo)
                );
                let o = session.exec(&cmd, 60).await.map_err(|e| e.to_string())?;
                Ok(format!("{}{}\n(exit {})", o.stdout, o.stderr, o.code.map(|c| c.to_string()).unwrap_or_default()))
            }.await;
            let _ = tx.send(match res { Ok(t) => Ev::AdminOutput(id, "agent install".into(), t), Err(e) => Ev::Notice(format!("agent install: {e}"), true) });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_agent_binary_by_arch() {
        let d = tempfile::tempdir().unwrap();
        assert!(find_agent_binary("amd64", Some(d.path().to_str().unwrap()), None).is_none());
        std::fs::write(d.path().join("tersh-agent-linux-amd64"), b"x").unwrap();
        assert!(find_agent_binary("amd64", Some(d.path().to_str().unwrap()), None).is_some());
        assert!(
            find_agent_binary("arm64", Some(d.path().to_str().unwrap()), Some(d.path())).is_none()
        );
        assert!(find_agent_binary("amd64", None, Some(d.path())).is_some());
    }

    #[test]
    fn tab_layout() {
        assert_eq!(tab_title(0), "Services");
        assert_eq!(tab_title(TAB_SHELL), "Shell");
        assert_eq!(tab_title(TAB_AGENT), "Agent");
        assert_eq!(TAB_COUNT, 12);
    }

    #[test]
    fn output_is_bounded() {
        let big = "x".repeat(1000) + "\n";
        let lines = limit_lines(&big.repeat(1000));
        assert_eq!(lines.len(), 300);
        assert!(lines[0].chars().count() <= 400);
    }
}
