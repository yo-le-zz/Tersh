//! Fleet runbooks, folder sync, tunnels, jump hosts, audit, recordings,
//! alerts, backups and scheduled tasks. All are reached from the palette.

use crate::app::{App, ConfirmAction, Ev, Modal, PalAction, PromptKind, Screen};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;
use tersh_core::alerts::{AlertRule, HookKind, Metric, Webhook};
use tersh_core::runbook::{self, Row, Runbook, Task};
use tersh_core::{audit, backup, cast, config::Tunnel as SavedTunnel, history, keyscan};
use tersh_ssh::sync::{self, Job};
use tersh_ssh::tunnel::Tunnel;

/// One palette entry; most ask for one line of input.
#[derive(Debug, Clone)]
pub enum Tool {
    Runbook,
    RunbookExport,
    Sync,
    RateLimit,
    Excludes,
    Transfers,
    TunnelAdd,
    Tunnels,
    TunnelRemove,
    Jump,
    AuditView,
    AuditVerify,
    AuditExport,
    Record,
    Recordings,
    RecordingSearch,
    Replay,
    AlertAdd,
    AlertList,
    AlertRemove,
    WebhookAdd,
    AlertAck,
    AlertSilence,
    Backup,
    BackupPass(PathBuf),
    Restore,
    RestorePass(PathBuf, Vec<String>, bool),
    TaskAdd,
    Tasks,
    TaskRemove,
}

pub const TOOLS: &[(&str, Tool, &str)] = &[
    (
        "Fleet: run a runbook",
        Tool::Runbook,
        "runbook.toml [all|group:NAME|workspace:NAME|server:NAME]",
    ),
    (
        "Fleet: export last results",
        Tool::RunbookExport,
        "file.csv or file.json",
    ),
    (
        "Sync: folder (preview first)",
        Tool::Sync,
        "push|pull|mirror-push|mirror-pull LOCAL_DIR (remote: current SFTP folder)",
    ),
    (
        "Sync: speed limit",
        Tool::RateLimit,
        "KiB per second, 0 for none",
    ),
    (
        "Sync: excluded patterns",
        Tool::Excludes,
        "comma separated, e.g. *.log, node_modules/ (empty clears)",
    ),
    ("Transfers: running", Tool::Transfers, ""),
    (
        "Tunnel: open and save",
        Tool::TunnelAdd,
        "LOCAL_PORT host:port|socks [auto]",
    ),
    ("Tunnel: status", Tool::Tunnels, ""),
    ("Tunnel: remove", Tool::TunnelRemove, "LOCAL_PORT"),
    (
        "Server: set jump host of the active server",
        Tool::Jump,
        "target=jump (server names; nothing after = removes the jump host)",
    ),
    ("Audit: view", Tool::AuditView, ""),
    ("Audit: verify integrity", Tool::AuditVerify, ""),
    ("Audit: export", Tool::AuditExport, "destination file"),
    (
        "Recording: start or stop (active terminal)",
        Tool::Record,
        "",
    ),
    ("Recording: list", Tool::Recordings, ""),
    ("Recording: search", Tool::RecordingSearch, "text"),
    (
        "Recording: replay",
        Tool::Replay,
        "file name from the list [speed]",
    ),
    (
        "Alerts: add rule",
        Tool::AlertAdd,
        "cpu|memory|disk|temperature THRESHOLD [SECONDS] [group] [critical]",
    ),
    ("Alerts: rules and webhooks", Tool::AlertList, ""),
    ("Alerts: remove", Tool::AlertRemove, "rule N or webhook N"),
    (
        "Alerts: add webhook",
        Tool::WebhookAdd,
        "slack|discord|ntfy https://...",
    ),
    ("Alerts: acknowledge", Tool::AlertAck, ""),
    (
        "Alerts: silence the active server",
        Tool::AlertSilence,
        "minutes",
    ),
    (
        "Backup: create (encrypted)",
        Tool::Backup,
        "destination file",
    ),
    (
        "Backup: restore",
        Tool::Restore,
        "file [servers,config,themes,secrets,plugins] [overwrite]",
    ),
    (
        "Schedule: add task",
        Tool::TaskAdd,
        "runbook.toml target 15m|2h|daily@07:30 (UTC)",
    ),
    ("Schedule: tasks", Tool::Tasks, ""),
    ("Schedule: remove task", Tool::TaskRemove, "number"),
];

impl Tool {
    pub fn secret(&self) -> bool {
        matches!(self, Tool::BackupPass(_) | Tool::RestorePass(..))
    }
}

/// Something shown to the user and waiting for `y`.
pub enum PendingTool {
    Runbook(Runbook, String),
    Sync(String, Job, Box<tersh_core::syncplan::Plan>, bool),
}

pub struct Replay {
    pub cast: cast::Cast,
    pub parser: vt100::Parser,
    pub next: usize,
    pub started: Instant,
    pub speed: f64,
}

impl Replay {
    /// Feeds everything due by now; true when something changed.
    pub fn advance(&mut self) -> bool {
        let now = self.started.elapsed().as_secs_f64() * self.speed;
        let first = self.next;
        while let Some((at, data)) = self.cast.events.get(self.next) {
            if *at > now {
                break;
            }
            self.parser.process(data.as_bytes());
            self.next += 1;
        }
        self.next != first
    }
}

fn list_window(app: &mut App, title: &str, mut lines: Vec<String>) {
    if lines.is_empty() {
        lines.push("(nothing)".into());
    }
    let text = crate::contrib::clean(&lines.join("\n"), 200_000);
    app.modal = Modal::Text {
        title: title.to_string(),
        lines: crate::docs::wrap(&text, 100),
        scroll: 0,
    };
}

fn expand(s: &str) -> PathBuf {
    keyscan::expand_home(s.trim())
}

impl App {
    pub fn audit(&self, kind: &str, server: &str, detail: &str) {
        if let Ok(mut log) = self.audit.lock() {
            // A full disk must not stop the work; `Audit: verify` shows the gap.
            let _ = log.append(kind, server, detail);
        }
    }

    pub fn server_name(&self, id: &str) -> String {
        self.inventory
            .get(id)
            .map_or_else(|| id.to_string(), |s| s.name.clone())
    }

    fn audit_path(&self) -> PathBuf {
        self.paths.data_dir.join("audit.log")
    }

    fn recordings_dir(&self) -> PathBuf {
        self.paths.data_dir.join("recordings")
    }

    pub fn tool(&mut self, t: Tool) {
        let hint = TOOLS
            .iter()
            .find(|x| std::mem::discriminant(&x.1) == std::mem::discriminant(&t))
            .map_or("", |x| x.2);
        if hint.is_empty() {
            self.tool_run(t, String::new());
        } else {
            self.modal = Modal::Prompt {
                title: hint.to_string(),
                input: String::new(),
                kind: PromptKind::Tool(t),
            };
        }
    }

    pub fn tool_run(&mut self, t: Tool, input: String) {
        if let Err(e) = self.try_tool(t, input.trim()) {
            self.notify(e, true);
        }
    }

    fn try_tool(&mut self, t: Tool, input: &str) -> Result<(), String> {
        let words: Vec<&str> = input.split_whitespace().collect();
        match t {
            Tool::Runbook => {
                let file = words.first().ok_or("give a runbook file")?;
                let target = input[file.len()..].trim();
                let target = if target.is_empty() { "all" } else { target };
                let text = std::fs::read_to_string(expand(file)).map_err(|e| e.to_string())?;
                let book = Runbook::from_toml(&text).map_err(|e| e.to_string())?;
                let names = self.target_names(target);
                if names.is_empty() {
                    return Err(format!("no connected server matches '{target}'"));
                }
                let mut q = format!(
                    "Dry run of '{}' on {}: {}.\n",
                    book.name,
                    names.len(),
                    names.join(", ")
                );
                for s in &book.steps {
                    q.push_str(&format!("\n{}: {}", s.name, s.run));
                }
                if !book.dangerous().is_empty() {
                    q.push_str("\n\nWARNING: contains destructive or privileged commands.");
                }
                q.push_str("\n\nPress y to run.");
                self.ask_tool(PendingTool::Runbook(book, target.to_string()), &q);
            }
            Tool::RunbookExport => {
                if self.last_rows.is_empty() {
                    return Err("no results yet".into());
                }
                let out = if input.ends_with(".json") {
                    serde_json::to_string_pretty(&self.last_rows).map_err(|e| e.to_string())?
                } else {
                    runbook::to_csv(&self.last_rows)
                };
                std::fs::write(expand(input), out).map_err(|e| e.to_string())?;
                self.notify("results exported", false);
            }
            Tool::Sync => {
                let (mode, dir) = input.split_once(' ').ok_or("usage: push|pull LOCAL_DIR")?;
                let (mirror, push) = match mode {
                    "push" => (false, true),
                    "pull" => (false, false),
                    "mirror-push" => (true, true),
                    "mirror-pull" => (true, false),
                    _ => return Err("unknown mode".into()),
                };
                let c = self.active_conn().ok_or("connect to a server first")?;
                let s = c.sftp.as_ref().ok_or("open the SFTP screen first")?;
                let local = expand(dir);
                if push && !local.is_dir() {
                    return Err("the local folder does not exist".into());
                }
                let job = Job {
                    local,
                    remote: s.cwd.clone(),
                    push,
                    excludes: self.config.sync_excludes.clone(),
                };
                let (sftp, tx, id) = (s.session.clone(), self.tx(), c.server.id.clone());
                self.notify("comparing...", false);
                self.rt.spawn(async move {
                    let res = sync::compare(&sftp, &job).await;
                    let _ = tx.send(match res {
                        Ok(p) => Ev::SyncPlanned(id, job, Box::new(p), mirror),
                        Err(e) => Ev::Notice(format!("sync: {e}"), true),
                    });
                });
            }
            Tool::RateLimit => {
                self.config.rate_limit_kib = input.parse().map_err(|_| "enter a number")?;
                tersh_ssh::sftp::set_rate_limit(self.config.rate_limit_kib.saturating_mul(1024));
                self.save_config();
            }
            Tool::Excludes => {
                self.config.sync_excludes = input
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                self.save_config();
            }
            Tool::Transfers => {
                let lines = self
                    .transfers
                    .iter()
                    .map(|(l, (d, t))| {
                        let note = self.transfer_notes.get(l).map_or("", String::as_str);
                        format!("{l}  {}%  {note}", d * 100 / (*t).max(1))
                    })
                    .collect();
                list_window(self, "Transfers (2 at a time; X in SFTP cancels)", lines);
            }
            Tool::TunnelAdd => {
                let id = self.active.clone().ok_or("connect to a server first")?;
                let listen: u16 = words
                    .first()
                    .and_then(|p| p.parse().ok())
                    .filter(|p| *p > 0)
                    .ok_or("give a local port")?;
                let target = words.get(1).ok_or("give host:port or socks")?;
                let target = if *target == "socks" {
                    String::new()
                } else {
                    split_target(target).ok_or("target must be host:port")?;
                    target.to_string()
                };
                let saved = SavedTunnel {
                    server: self.server_name(&id),
                    listen,
                    target,
                    auto: words.get(2) == Some(&"auto"),
                };
                self.config.tunnels.retain(|t| t.listen != listen);
                self.config.tunnels.push(saved.clone());
                self.save_config();
                self.tunnels.remove(&listen);
                self.open_tunnel(&id, &saved);
            }
            Tool::Tunnels => {
                let lines = self
                    .config
                    .tunnels
                    .iter()
                    .map(|t| {
                        let to = if t.target.is_empty() {
                            "SOCKS5 proxy"
                        } else {
                            &t.target
                        };
                        let state = self.tunnels.get(&t.listen).map_or_else(
                            || "closed".to_string(),
                            |(_, x)| {
                                use std::sync::atomic::Ordering::Relaxed;
                                format!(
                                    "open, {} active, {} total, {} B",
                                    x.stats.open.load(Relaxed),
                                    x.stats.total.load(Relaxed),
                                    x.stats.bytes.load(Relaxed)
                                )
                            },
                        );
                        let auto = if t.auto { ", auto" } else { "" };
                        format!(
                            "127.0.0.1:{} -> {to} via {}{auto}: {state}",
                            t.listen, t.server
                        )
                    })
                    .collect();
                list_window(self, "Tunnels", lines);
            }
            Tool::TunnelRemove => {
                let port: u16 = input.parse().map_err(|_| "enter the local port")?;
                self.tunnels.remove(&port);
                self.config.tunnels.retain(|t| t.listen != port);
                self.save_config();
            }
            Tool::Jump => {
                let (target, jump) = input.split_once('=').ok_or("write target=jump")?;
                let (target, jump) = (target.trim(), jump.trim());
                let mut inv = self.inventory.clone();
                let server = inv
                    .servers
                    .iter_mut()
                    .find(|s| s.name == target)
                    .ok_or("unknown server")?;
                server.jump = (!jump.is_empty()).then(|| jump.to_string());
                let changed = server.clone();
                inv.jump_chain(&changed).map_err(|e| e.to_string())?;
                self.inventory = inv;
                self.save_inventory();
                self.notify("jump host saved", false);
            }
            Tool::AuditView => {
                let lines = audit::read(&self.audit_path(), 500)
                    .iter()
                    .rev()
                    .map(|e| format!("{} {} {} {}", utc(e.time), e.kind, e.server, e.detail))
                    .collect();
                list_window(self, "Audit log (newest first)", lines);
            }
            Tool::AuditVerify => {
                let n = audit::verify(&self.audit_path()).map_err(|e| e.to_string())?;
                self.notify(format!("audit log intact ({n} entries)"), false);
            }
            Tool::AuditExport => {
                std::fs::copy(self.audit_path(), expand(input)).map_err(|e| e.to_string())?;
                self.notify("audit log exported", false);
            }
            Tool::Record => self.toggle_recording()?,
            Tool::Recordings => {
                let mut lines: Vec<String> = self
                    .recordings()
                    .iter()
                    .filter_map(|p| p.file_name()?.to_str().map(String::from))
                    .collect();
                lines.push(format!("Folder: {}", self.recordings_dir().display()));
                list_window(self, "Recordings (asciicast v2)", lines);
            }
            Tool::RecordingSearch => {
                let mut lines = Vec::new();
                for path in self.recordings() {
                    let Ok(c) = read_cast(&path) else { continue };
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
                    for (at, line) in cast::search(&c, input).into_iter().take(20) {
                        lines.push(format!("{name} @{at:.0}s: {line}"));
                    }
                }
                list_window(self, "Search results", lines);
            }
            Tool::Replay => {
                let name = words.first().ok_or("give a file name")?;
                let speed = words.get(1).and_then(|s| s.parse().ok()).unwrap_or(1.0f64);
                if name.contains(['/', '\\']) {
                    return Err("give a name from the list".into());
                }
                let c = read_cast(&self.recordings_dir().join(name))?;
                self.replay = Some(Replay {
                    parser: vt100::Parser::new(c.rows, c.cols, 0),
                    cast: c,
                    next: 0,
                    started: Instant::now(),
                    speed: speed.clamp(0.1, 100.0),
                });
                self.modal = Modal::Replay;
            }
            Tool::AlertAdd => {
                let metric = match words.first() {
                    Some(&"cpu") => Metric::Cpu,
                    Some(&"memory") => Metric::Memory,
                    Some(&"disk") => Metric::Disk,
                    Some(&"temperature") => Metric::Temperature,
                    _ => return Err("unknown metric".into()),
                };
                let threshold = words
                    .get(1)
                    .and_then(|v| v.parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                    .ok_or("give a threshold")?;
                self.config.alerts.push(AlertRule {
                    metric,
                    threshold,
                    for_secs: words.get(2).and_then(|v| v.parse().ok()).unwrap_or(0),
                    group: words
                        .get(3)
                        .filter(|g| **g != "critical")
                        .map(|s| s.to_string()),
                    critical: words.iter().skip(2).any(|w| *w == "critical"),
                });
                self.alerts = Default::default();
                self.alerting.clear();
                self.save_config();
            }
            Tool::AlertList => {
                let mut lines: Vec<String> = self
                    .config
                    .alerts
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        format!(
                            "rule {}: {}{:?} >= {} for {}s {}",
                            i + 1,
                            if r.critical { "critical " } else { "" },
                            r.metric,
                            r.threshold,
                            r.for_secs,
                            r.group.as_deref().unwrap_or("all groups")
                        )
                    })
                    .collect();
                lines.extend(self.config.webhooks.iter().enumerate().map(|(i, w)| {
                    // The address is a credential: only its host is shown.
                    let host = tersh_core::netguard::parse(&w.url).map_or_default(|u| u.host);
                    format!("webhook {}: {:?} {host}", i + 1, w.kind)
                }));
                list_window(self, "Alerts", lines);
            }
            Tool::AlertRemove => {
                let n = words
                    .get(1)
                    .and_then(|v| v.parse::<usize>().ok())
                    .and_then(|v| v.checked_sub(1))
                    .ok_or("write: rule N or webhook N")?;
                match words.first() {
                    Some(&"rule") if n < self.config.alerts.len() => {
                        self.config.alerts.remove(n);
                        self.alerts = Default::default();
                        self.alerting.clear();
                    }
                    Some(&"webhook") if n < self.config.webhooks.len() => {
                        self.config.webhooks.remove(n);
                    }
                    _ => return Err("nothing with this number".into()),
                }
                self.save_config();
            }
            Tool::WebhookAdd => {
                let kind = match words.first() {
                    Some(&"slack") => HookKind::Slack,
                    Some(&"discord") => HookKind::Discord,
                    Some(&"ntfy") => HookKind::Ntfy,
                    _ => return Err("kind must be slack, discord or ntfy".into()),
                };
                let url = words.get(1).ok_or("give the address")?.to_string();
                if !tersh_net::http_url_ok(&url) {
                    return Err("only https (or http on a private address)".into());
                }
                self.config.webhooks.push(Webhook { kind, url });
                self.save_config();
            }
            Tool::AlertAck => {
                let n = self.alerts.acknowledge();
                self.notify(format!("{n} alert(s) acknowledged"), false);
            }
            Tool::AlertSilence => {
                let id = self.active.clone().ok_or("no active server")?;
                let min: u64 = input.parse().map_err(|_| "enter minutes")?;
                self.alerts
                    .silence(&id, history::now() + min.min(10_000) * 60);
                self.notify("alerts silenced", false);
            }
            Tool::Backup => {
                if input.is_empty() {
                    return Err("give a file".into());
                }
                self.ask_secret(
                    "Backup passphrase (8+ characters)",
                    Tool::BackupPass(expand(input)),
                );
            }
            Tool::BackupPass(path) => {
                let n = backup::create(&self.paths, input, &path).map_err(|e| e.to_string())?;
                self.audit("backup", "", &format!("{n} files"));
                self.notify(format!("{n} files saved, encrypted"), false);
            }
            Tool::Restore => {
                let file = words.first().ok_or("give a file")?;
                let parts = words
                    .iter()
                    .skip(1)
                    .filter(|w| **w != "overwrite")
                    .flat_map(|w| w.split(','))
                    .map(String::from)
                    .collect::<Vec<_>>();
                if parts
                    .iter()
                    .any(|p| p != "plugins" && !backup::PARTS.contains(&p.as_str()))
                {
                    return Err("parts are servers, config, themes, secrets, plugins".into());
                }
                let overwrite = words.contains(&"overwrite");
                self.ask_secret(
                    "Backup passphrase",
                    Tool::RestorePass(expand(file), parts, overwrite),
                );
            }
            Tool::RestorePass(path, parts, overwrite) => {
                let mut parts: Vec<&str> = parts.iter().map(String::as_str).collect();
                if parts.is_empty() {
                    // Plugins are programs: they are restored only when asked for.
                    parts = backup::PARTS.to_vec();
                }
                let r = backup::restore(&self.paths, input, &path, &parts, overwrite)
                    .map_err(|e| e.to_string())?;
                self.audit("restore", "", &r.restored.join(" "));
                let mut lines: Vec<String> =
                    r.restored.iter().map(|f| format!("restored {f}")).collect();
                lines.extend(r.kept.iter().map(|f| format!("kept existing {f}")));
                lines.push(
                    "Restart Tersh now so that nothing overwrites the restored files.".into(),
                );
                // Saving the settings in memory would undo the restore.
                self.frozen = true;
                list_window(self, "Restore", lines);
            }
            Tool::TaskAdd => {
                let [file, target, every] = words[..] else {
                    return Err("write: runbook.toml target every".into());
                };
                let task = Task {
                    runbook: expand(file)
                        .canonicalize()
                        .map_err(|e| e.to_string())?
                        .display()
                        .to_string(),
                    target: target.to_string(),
                    every: every.to_string(),
                };
                if !task.is_valid() {
                    return Err("interval must be like 15m, 2h or daily@07:30".into());
                }
                self.config.tasks.push(task);
                self.save_config();
            }
            Tool::Tasks => {
                let lines = self
                    .config
                    .tasks
                    .iter()
                    .enumerate()
                    .map(|(i, t)| {
                        format!("{}: {} on {} every {}", i + 1, t.runbook, t.target, t.every)
                    })
                    .chain(std::iter::once(
                        "Tasks run while Tersh is open; results are in the audit log.".into(),
                    ))
                    .collect();
                list_window(self, "Scheduled tasks", lines);
            }
            Tool::TaskRemove => {
                let n: usize = input.parse().map_err(|_| "enter a number")?;
                if n == 0 || n > self.config.tasks.len() {
                    return Err("no such task".into());
                }
                self.config.tasks.remove(n - 1);
                self.task_runs.clear();
                self.save_config();
            }
        }
        Ok(())
    }

    fn ask_secret(&mut self, title: &str, t: Tool) {
        self.modal = Modal::Prompt {
            title: title.to_string(),
            input: String::new(),
            kind: PromptKind::Tool(t),
        };
    }

    fn ask_tool(&mut self, pending: PendingTool, question: &str) {
        self.pending_tool = Some(pending);
        self.modal = Modal::Confirm {
            text: crate::contrib::clean(question, 2000),
            action: ConfirmAction::Tool,
        };
    }

    pub fn run_pending_tool(&mut self) {
        match self.pending_tool.take() {
            Some(PendingTool::Runbook(book, target)) => self.run_runbook(book, &target, false),
            Some(PendingTool::Sync(id, job, plan, mirror)) => {
                self.run_sync(&id, job, *plan, mirror)
            }
            None => {}
        }
    }

    fn target_names(&self, target: &str) -> Vec<String> {
        let mut v: Vec<String> = self
            .conns
            .values()
            .filter(|c| runbook::targets(target, &c.server, &self.inventory.workspaces))
            .map(|c| c.server.name.clone())
            .collect();
        v.sort();
        v
    }

    fn run_runbook(&mut self, book: Runbook, target: &str, scheduled: bool) {
        let hosts: Vec<_> = self
            .conns
            .values()
            .filter(|c| runbook::targets(target, &c.server, &self.inventory.workspaces))
            .map(|c| (c.server.name.clone(), c.session.clone()))
            .collect();
        for (name, _) in &hosts {
            self.audit("runbook", name, &book.name);
        }
        let tx = self.tx();
        self.notify(format!("running '{}'...", book.name), false);
        self.rt.spawn(async move {
            let slots = Arc::new(tokio::sync::Semaphore::new(book.concurrency));
            let book = Arc::new(book);
            let mut set = tokio::task::JoinSet::new();
            for (server, session) in hosts {
                let (slots, book) = (slots.clone(), book.clone());
                set.spawn(async move {
                    let _slot = slots.acquire_owned().await;
                    let mut rows = Vec::new();
                    for step in &book.steps {
                        let start = Instant::now();
                        let (ok, code, output) = match session.exec(&step.run, step.timeout).await {
                            Ok(o) => (
                                o.code == Some(0),
                                o.code,
                                format!("{}{}", o.stdout, o.stderr),
                            ),
                            Err(e) => (false, None, e.to_string()),
                        };
                        rows.push(Row {
                            server: server.clone(),
                            step: step.name.clone(),
                            ok,
                            code,
                            millis: start.elapsed().as_millis() as u64,
                            output: output.chars().take(4000).collect(),
                        });
                        if !ok && book.stop_on_error {
                            break;
                        }
                    }
                    rows
                });
            }
            let mut rows = Vec::new();
            while let Some(r) = set.join_next().await {
                rows.extend(r.unwrap_or_default());
            }
            rows.sort_by(|a, b| a.server.cmp(&b.server));
            let _ = tx.send(Ev::Runbook(book.name.clone(), rows, scheduled));
        });
    }

    pub fn on_runbook(&mut self, name: String, rows: Vec<Row>, scheduled: bool) {
        let failed: Vec<String> = rows
            .iter()
            .filter(|r| !r.ok)
            .map(|r| format!("{} ({})", r.server, r.step))
            .collect();
        let summary = format!("'{name}': {} steps, {} failed", rows.len(), failed.len());
        self.audit(
            "runbook-result",
            "",
            &format!("{summary} {}", failed.join(", ")),
        );
        if scheduled && !failed.is_empty() {
            self.send_webhooks(&format!("Tersh task {summary}: {}", failed.join(", ")));
        }
        self.notify(summary.clone(), !failed.is_empty());
        let mut lines = vec![summary, String::new()];
        for r in &rows {
            let mark = if r.ok { "OK  " } else { "FAIL" };
            lines.push(format!(
                "{mark} {} · {} ({} ms)",
                r.server, r.step, r.millis
            ));
            lines.extend(r.output.lines().take(10).map(|l| format!("     {l}")));
        }
        self.last_rows = rows;
        if !scheduled && self.screen != Screen::Terminal && matches!(self.modal, Modal::None) {
            list_window(self, "Runbook results", lines);
        }
    }

    pub fn on_sync_planned(
        &mut self,
        id: String,
        job: Job,
        plan: Box<tersh_core::syncplan::Plan>,
        mirror: bool,
    ) {
        let deletions = if mirror { plan.extra.len() } else { 0 };
        if plan.new.is_empty() && plan.changed.is_empty() && deletions == 0 {
            return self.notify("sync: already up to date", false);
        }
        // A confirmation must never appear under keys meant for something else.
        if self.screen != Screen::Sftp || !matches!(self.modal, Modal::None) {
            return self.notify(
                "sync preview dropped: run it again from the SFTP screen",
                true,
            );
        }
        let mut q = format!(
            "Sync preview: {} new, {} changed, {} identical, {} to DELETE ({} bytes to copy).\n",
            plan.new.len(),
            plan.changed.len(),
            plan.same,
            deletions,
            plan.bytes
        );
        if mirror {
            for f in plan.extra.iter().take(10) {
                q.push_str(&format!("\ndelete {f}"));
            }
        }
        q.push_str("\n\nPress y to apply (copies are checked with SHA-256).");
        self.ask_tool(PendingTool::Sync(id, job, plan, mirror), &q);
    }

    fn run_sync(&mut self, id: &str, job: Job, plan: tersh_core::syncplan::Plan, mirror: bool) {
        let Some(c) = self.conns.get(id) else { return };
        let Some(s) = c.sftp.as_ref() else { return };
        let (session, sftp, tx) = (c.session.clone(), s.session.clone(), self.tx());
        let label = format!("sync {}:{}", c.server.name, job.remote);
        if self.tree_cancels.contains_key(&label) {
            return self.notify("this folder is already being synchronised", true);
        }
        self.audit("sync", &c.server.name, &job.remote);
        let cancel = Arc::new(AtomicBool::new(false));
        self.tree_cancels
            .insert(label.clone(), (cancel.clone(), label.clone()));
        self.transfers.insert(label.clone(), (0, 0));
        self.rt.spawn(async move {
            let o = sync::apply(&session, &sftp, &job, &plan, mirror, true, &cancel).await;
            let _ = tx.send(Ev::SyncDone(label, o));
        });
    }

    pub fn on_sync_done(&mut self, label: String, o: sync::Outcome) {
        self.transfer_finished(&label);
        let summary = format!(
            "{label}: {} copied, {} verified, {} deleted, {} errors",
            o.copied,
            o.verified,
            o.deleted,
            o.errors.len()
        );
        self.notify(summary.clone(), !o.errors.is_empty());
        if !o.errors.is_empty() {
            let mut lines = vec![summary];
            lines.extend(o.errors);
            self.last_report = Some((label, lines));
        }
        if let Some(id) = self.active.clone() {
            self.sftp_refresh(&id);
        }
    }

    pub fn open_tunnel(&mut self, id: &str, t: &SavedTunnel) {
        let Some(c) = self.conns.get(id) else { return };
        let (session, tx, id) = (c.session.clone(), self.tx(), id.to_string());
        let target = split_target(&t.target);
        let listen = t.listen;
        self.audit("tunnel", &t.server, &format!("{listen} -> {}", t.target));
        self.rt.spawn(async move {
            let _ = tx.send(match Tunnel::start(session, listen, target).await {
                Ok(x) => Ev::TunnelUp(id, x),
                Err(e) => Ev::Notice(format!("tunnel: {e}"), true),
            });
        });
    }

    pub fn on_tunnel_up(&mut self, id: String, t: Tunnel) {
        if self.conns.contains_key(&id) {
            self.notify(format!("tunnel open on 127.0.0.1:{}", t.port), false);
            self.tunnels.insert(t.port, (id, t));
        }
    }

    pub fn auto_tunnels(&mut self, id: &str) {
        let name = self.server_name(id);
        let wanted: Vec<SavedTunnel> = self
            .config
            .tunnels
            .iter()
            .filter(|t| t.auto && t.server == name)
            .cloned()
            .collect();
        for t in wanted {
            self.open_tunnel(id, &t);
        }
    }

    /// Releases what belonged to a connection that is gone.
    pub fn forget_connection(&mut self, id: &str) {
        self.tunnels.retain(|_, (owner, _)| owner != id);
        self.recorders.remove(id);
    }

    fn toggle_recording(&mut self) -> Result<(), String> {
        let id = self.active.clone().ok_or("no active server")?;
        if self.recorders.remove(&id).is_some() {
            self.notify("recording stopped", false);
            return Ok(());
        }
        let size = self
            .conns
            .get(&id)
            .and_then(|c| c.shell.as_ref())
            .ok_or("open the terminal first")?
            .size;
        let name: String = self
            .server_name(&id)
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .take(40)
            .collect();
        let path = self
            .recordings_dir()
            .join(format!("{name}-{}.cast", history::now()));
        let rec = cast::Recorder::create(&path, size.1, size.0).map_err(|e| e.to_string())?;
        self.recorders.insert(id.clone(), rec);
        self.audit("recording", &self.server_name(&id), "started");
        self.notify("recording (same palette entry stops it)", false);
        Ok(())
    }

    fn recordings(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(self.recordings_dir())
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "cast"))
            .collect();
        v.sort();
        v
    }

    pub fn send_webhooks(&mut self, text: &str) {
        for w in self.config.webhooks.clone() {
            let (kind, body) = w.payload(text);
            let tx = self.tx();
            std::thread::spawn(move || {
                let headers = [("content-type".to_string(), kind.to_string())].into();
                let res = tersh_net::http_request("POST", &w.url, &headers, Some(&body), 15);
                if !res.is_ok_and(|r| r.status < 300) {
                    let _ = tx.send(Ev::Notice("an alert webhook failed".into(), true));
                }
            });
        }
    }

    /// Called on every turn of the main loop.
    pub fn tick(&mut self) {
        if let (Modal::Replay, Some(r)) = (&self.modal, self.replay.as_mut()) {
            self.dirty |= r.advance();
        }
        let now = history::now();
        if now == self.last_tick {
            return;
        }
        self.last_tick = now;
        for (i, task) in self.config.tasks.clone().into_iter().enumerate() {
            let since = *self.task_runs.entry(i).or_insert(now);
            if !task.due(since, now) {
                continue;
            }
            self.task_runs.insert(i, now);
            let book = std::fs::read_to_string(&task.runbook)
                .map_err(|e| e.to_string())
                .and_then(|s| Runbook::from_toml(&s).map_err(|e| e.to_string()));
            let problem = match book {
                Err(e) => Some(e),
                // Nothing destructive ever runs unattended.
                Ok(b) if !b.dangerous().is_empty() => {
                    Some("it contains destructive commands".into())
                }
                Ok(b) if self.target_names(&task.target).is_empty() => Some(format!(
                    "no connected server for '{}' ({})",
                    task.target, b.name
                )),
                Ok(b) => {
                    self.run_runbook(b, &task.target, true);
                    None
                }
            };
            if let Some(p) = problem {
                let text = format!("task {} not run: {p}", i + 1);
                self.audit("task", "", &text);
                self.send_webhooks(&format!("Tersh {text}"));
                self.notify(text, true);
            }
        }
    }

    pub fn tool_entries() -> impl Iterator<Item = (String, PalAction)> {
        TOOLS
            .iter()
            .map(|(label, t, _)| (label.to_string(), PalAction::Tool(t.clone())))
    }
}

fn read_cast(path: &std::path::Path) -> Result<cast::Cast, String> {
    let big = std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 80 * 1024 * 1024;
    if big {
        return Err("recording is too large".into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    cast::parse(&text).map_err(|e| e.to_string())
}

/// `host:port` or `[v6]:port`.
fn split_target(t: &str) -> Option<(String, u16)> {
    let (host, port) = t.rsplit_once(':')?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let port: u16 = port.parse().ok()?;
    (!host.is_empty() && port > 0).then(|| (host.to_string(), port))
}

/// `YYYY-MM-DD HH:MM:SS` in UTC.
fn utc(t: u64) -> String {
    let (days, rest) = (t / 86_400, t % 86_400);
    // Civil date from a day count (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(split_target("[::1]:80"), Some(("::1".into(), 80)));
        assert_eq!(split_target("db"), None);
        assert_eq!(utc(0), "1970-01-01 00:00:00");
        assert_eq!(utc(1_798_243_200), "2026-12-26 00:00:00");
    }
}
