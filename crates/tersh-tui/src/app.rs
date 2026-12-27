//! Application state, event handling and the Servers screen.
//! Feature areas live in sibling modules (`admin`, `files`, `plug`, `settings`).

use crate::contrib::Action;
use crate::term;
use crate::util;
use crate::util_more::{dropped_paths, key_spec_of};
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Rect;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tersh_core::admin::{Caps, Module, Planned, Table};
use tersh_core::agent::{Extended, Sample};
use tersh_core::alerts::{self, Metric};
use tersh_core::config::Config;
use tersh_core::discovery::Device;
use tersh_core::history::History as ConnHistory;
use tersh_core::keybindings::{self, KeySpec};
use tersh_core::metrics::{self, Derived, History, Snapshot};
use tersh_core::model::{Auth, Inventory, Server, Workspace};
use tersh_core::plugin::{HostMessage, Permission};
use tersh_core::theme::Theme;
use tersh_core::vault::Vault;
use tersh_core::{keystore, ssh_config, tpm, Paths};
use tersh_net::{Offer, Preview};
use tersh_plugin::{Installed, PluginCall, PluginHandle, Store};
use tersh_ssh::sftp::RemoteEntry;
use tersh_ssh::transfer::TreeReport;
use tersh_ssh::{AuthSecrets, ExecOutput, Session, SftpSession, ShellCmd, ShellEvent, SshError};
use tokio::runtime::Handle;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Servers,
    Dashboard,
    Sftp,
    Terminal,
    Admin,
    Plugins,
    Themes,
    Settings,
    Views,
}

impl Screen {
    pub const ALL: [Screen; 9] = [
        Screen::Servers,
        Screen::Dashboard,
        Screen::Sftp,
        Screen::Terminal,
        Screen::Admin,
        Screen::Plugins,
        Screen::Themes,
        Screen::Settings,
        Screen::Views,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Screen::Servers => "Servers",
            Screen::Dashboard => "Dashboard",
            Screen::Sftp => "SFTP",
            Screen::Terminal => "Terminal",
            Screen::Admin => "Admin",
            Screen::Plugins => "Plugins",
            Screen::Themes => "Themes",
            Screen::Settings => "Settings",
            Screen::Views => "Views",
        }
    }
    pub fn slug(self) -> &'static str {
        match self {
            Screen::Servers => "servers",
            Screen::Dashboard => "dashboard",
            Screen::Sftp => "sftp",
            Screen::Terminal => "terminal",
            Screen::Admin => "admin",
            Screen::Plugins => "plugins",
            Screen::Themes => "themes",
            Screen::Settings => "settings",
            Screen::Views => "views",
        }
    }
    pub fn from_slug(s: &str) -> Option<Screen> {
        Screen::ALL.into_iter().find(|x| x.slug() == s)
    }
}

pub enum Ev {
    Connected(String, Arc<Session>),
    ConnectFailed(String, SshError),
    Metrics(String, Snapshot),
    MetricsErr(String, String),
    Disconnected(String),
    Reconnect(String),
    ShellData(String, Vec<u8>),
    ShellClosed(String),
    ShellReady(String, UnboundedSender<ShellCmd>),
    SftpReady(String, Arc<SftpSession>, String, Vec<RemoteEntry>),
    SftpListed(String, String, Vec<RemoteEntry>),
    SftpErr(String, String),
    Progress(String, u64, u64),
    TransferDone(String, Result<u64, String>),
    /// Status text of a running folder transfer (label, "n/m files · current").
    TreeNote(String, String),
    TreeDone(String, TreeReport),
    Runbook(String, Vec<tersh_core::runbook::Row>, bool),
    SyncPlanned(
        String,
        tersh_ssh::sync::Job,
        Box<tersh_core::syncplan::Plan>,
        bool,
    ),
    SyncDone(String, tersh_ssh::sync::Outcome),
    TunnelUp(String, tersh_ssh::tunnel::Tunnel),
    AdminCaps(String, Caps),
    AdminTable(String, Module, Result<Table, String>),
    AdminOutput(String, String, String),
    AgentInfo(String, String),
    AgentSamples(String, Vec<Sample>),
    Text(String, Vec<String>),
    EditReady(String, String, std::path::PathBuf),
    Catalog(Vec<Offer>, Vec<String>),
    PreviewReady(usize, Result<Preview, String>),
    CatalogDone(Result<String, String>),
    PluginStarted(String, PluginHandle),
    PluginFailed(String, String),
    Notice(String, bool),
    Devices(Vec<Device>),
    AgentExt(String, Extended),
}

pub struct Live {
    pub snap: Option<Snapshot>,
    pub derived: Derived,
    pub history: History,
    pub error: Option<String>,
    pub(crate) task: JoinHandle<()>,
}

pub struct ShellState {
    pub parser: vt100::Parser,
    pub tx: Option<UnboundedSender<ShellCmd>>,
    pub size: (u16, u16),
    pub closed: bool,
    pub sel: Option<((u16, u16), (u16, u16))>,
}

pub struct SftpState {
    pub session: Arc<SftpSession>,
    pub cwd: String,
    pub entries: Vec<RemoteEntry>,
    pub sel: usize,
}

pub struct Conn {
    pub server: Server,
    pub session: Arc<Session>,
    pub live: Live,
    pub shell: Option<ShellState>,
    pub sftp: Option<SftpState>,
    pub sftp_opening: bool,
    pub agent: bool,
    pub agent_ext: Option<Extended>,
}

pub struct Form {
    pub labels: Vec<&'static str>,
    pub values: Vec<String>,
    pub idx: usize,
}

pub enum Pending {
    Connect(String),
    Save(Box<util::NewServer>),
    Unlock,
}

/// What a plugin is waiting for while a dialog is open.
pub enum DialogKind {
    Ask,
    Text,
}

pub enum ConfirmAction {
    DeleteServer(String),
    DeleteRemote(String, String, bool),
    Admin(String, Planned),
    PluginWrite,
    Tool,
    FreeCommand(String, String),
    AgentInstall(String),
    AgentCommand(String, String),
    UninstallPlugin(String),
    RemoveRepo(usize),
    EnableBundled,
}

pub enum PromptKind {
    Mkdir,
    Upload,
    Rename(String),
    Copy(String),
    Move(String),
    Chmod(String),
    FindFiles,
    CompareLocal,
    NewWorkspace,
    AddRepo,
    ImportTheme,
    ExportTheme,
    AgentDir,
    Rebind(String),
    AdminFilter,
    InstallPluginArchive,
    KeyFolder(Box<crate::auth::Draft>),
    KeyManual(Box<crate::auth::Draft>),
    PluginAsk(bool),
    ScanSubnet,
    MakerHex,
    MakerSave,
    Tool(crate::features::Tool),
}

#[derive(Clone)]
pub enum PalAction {
    Goto(Screen),
    Connect(String),
    AddServer,
    Import,
    Help,
    Quit,
    Disconnect(String),
    UnlockVault,
    Doc(usize),
    Discover,
    ThemeMaker,
    History,
    Workspaces,
    Tool(crate::features::Tool),
    PluginCommand(String, String),
    PluginAction(String, String),
    SftpAction(String, String),
    AdminTab(usize),
}

pub enum Modal {
    /// A recording being played (state in `App::replay`).
    Replay,
    None,
    Form(Form),
    Passphrase {
        create: bool,
        input: String,
        pending: Pending,
    },
    Confirm {
        text: String,
        action: ConfirmAction,
    },
    HostKey {
        host: String,
        port: u16,
        algo: String,
        fingerprint: String,
        stored: Option<String>,
    },
    Prompt {
        title: String,
        input: String,
        kind: PromptKind,
    },
    Info(String),
    Text {
        title: String,
        lines: Vec<String>,
        scroll: usize,
    },
    Help,
    Palette {
        input: String,
        sel: usize,
    },
    Choose {
        title: String,
        items: Vec<String>,
        sel: usize,
    },
    PluginPerms {
        id: String,
        perms: Vec<(Permission, bool)>,
        sel: usize,
    },
    InstallPreview {
        offer: usize,
        preview: Preview,
    },
    AuthChoice {
        draft: Box<crate::auth::Draft>,
        sel: usize,
    },
    KeyPicker {
        draft: Box<crate::auth::Draft>,
        dir: String,
        keys: Vec<tersh_core::keyscan::KeyInfo>,
        sel: usize,
    },
    Secret {
        title: String,
        input: String,
        draft: Box<crate::auth::Draft>,
        kind: crate::auth::SecretKind,
    },
    Devices {
        devices: Vec<Device>,
        sel: usize,
        scanning: bool,
    },
}

pub struct Notice {
    pub at: Instant,
    pub text: String,
    pub error: bool,
}

pub struct PluginUi {
    pub commands: Vec<(String, String, String)>,
    pub views: BTreeMap<(String, String), (String, String, Vec<f64>)>,
    /// (plugin, panel) -> (title, text, screen).
    pub panels: BTreeMap<(String, String), (String, String, String)>,
    pub actions: Vec<Action>,
    pub status: BTreeMap<String, String>,
    /// slot -> (plugin, text).
    pub overrides: BTreeMap<String, (String, String)>,
    pub sftp_actions: Vec<(String, String, String)>,
    pub admin_tools: Vec<(String, String, String, String)>,
    pub exposed: Vec<(String, String)>,
}

pub struct App {
    pub rt: Handle,
    pub paths: Paths,
    pub config: Config,
    pub inventory: Inventory,
    pub vault: Option<Vault>,
    pub known: tersh_core::known_hosts::KnownHosts,
    pub conn_history: ConnHistory,
    pub conns: HashMap<String, Conn>,
    pub screen: Screen,
    pub sel: usize,
    pub search: String,
    pub searching: bool,
    pub modal: Modal,
    pub notices: Vec<Notice>,
    pub themes: Vec<Theme>,
    pub theme_sel: usize,
    pub active: Option<String>,
    pub quit: bool,
    pub list_area: Rect,
    pub split_x: u16,
    pub dragging_split: bool,
    pub term_area: Rect,
    pub tab_hits: Vec<(Rect, Screen)>,
    pub alerting: HashSet<(String, Metric)>,
    pub transfers: BTreeMap<String, (u64, u64)>,
    /// Cancel flag and destination of every running transfer, by label.
    pub tree_cancels: BTreeMap<String, (Arc<AtomicBool>, String)>,
    pub transfer_notes: BTreeMap<String, String>,
    /// Errors of the last folder transfer that had some (title, lines).
    pub last_report: Option<(String, Vec<String>)>,
    pub audit: std::sync::Mutex<tersh_core::audit::Log>,
    pub pending_tool: Option<crate::features::PendingTool>,
    pub last_rows: Vec<tersh_core::runbook::Row>,
    /// Open forwards by local port, with the id of their server.
    pub tunnels: BTreeMap<u16, (String, tersh_ssh::tunnel::Tunnel)>,
    pub recorders: HashMap<String, tersh_core::cast::Recorder>,
    pub replay: Option<crate::features::Replay>,
    pub alerts: tersh_core::alerts::Engine,
    pub task_runs: HashMap<usize, u64>,
    pub last_tick: u64,
    /// At most two large transfers at a time; the others wait.
    pub transfer_slots: Arc<tokio::sync::Semaphore>,
    /// Set after a restore: settings in memory must not overwrite the files.
    pub frozen: bool,
    pub pending_host_retry: Option<String>,
    pub keys: BTreeMap<String, KeySpec>,
    pub reconnects: HashMap<String, u32>,
    pub compare_view: bool,
    pub admin: crate::admin::AdminState,
    pub plugins: Store,
    pub plugin_handles: HashMap<String, PluginHandle>,
    pub plugin_ui: PluginUi,
    pub plugin_calls_tx: UnboundedSender<PluginCall>,
    pub(crate) plugin_calls_rx: UnboundedReceiver<PluginCall>,
    pub plugin_sel: usize,
    pub plugin_view_catalog: bool,
    pub offers: Vec<Offer>,
    pub offer_sel: usize,
    pub catalog_errors: Vec<String>,
    pub catalog_loading: bool,
    pub settings_sel: usize,
    pub views_sel: usize,
    pub dirty: bool,
    pub plugin_cache: Vec<Installed>,
    pub pending_dialog: Option<(oneshot::Sender<HostMessage>, DialogKind)>,
    pub ask_answer: Option<String>,
    /// Plugin windows waiting for the current dialog to close.
    pub text_queue: VecDeque<(String, String, oneshot::Sender<HostMessage>)>,
    /// A plugin file write waiting for the user's confirmation.
    pub pending_write: Option<crate::plugapi::PendingWrite>,
    pub maker: Option<crate::maker::Maker>,
    pub preview_theme: Option<Theme>,
    pub announced: HashMap<(String, u16), String>,
    pub ext_view: bool,
    pub starting: HashSet<String>,
    pub pending_events: HashMap<String, Vec<(String, serde_json::Value)>>,
    pub pending_edit: Option<(String, String, std::path::PathBuf)>,
    pub(crate) tx: UnboundedSender<Ev>,
    pub(crate) rx: UnboundedReceiver<Ev>,
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

impl App {
    pub fn new(rt: Handle) -> Result<Self, String> {
        let paths = Paths::discover().map_err(|e| e.to_string())?;
        Self::with_paths(rt, paths)
    }

    pub fn with_paths(rt: Handle, paths: Paths) -> Result<Self, String> {
        paths.ensure().map_err(|e| e.to_string())?;
        let audit_log = tersh_core::audit::Log::open(&paths.data_dir.join("audit.log"));
        // Built-in plugins: write their manifests (disabled until the user enables them).
        tersh_plugins::install_bundled(&paths.plugins_dir())
            .map_err(|e| format!("cannot install built-in plugins: {e}"))?;
        let config = Config::load(&paths).map_err(|e| e.to_string())?;
        let inventory = Inventory::load(&paths).map_err(|e| e.to_string())?;
        let known = tersh_core::known_hosts::KnownHosts::load(&paths.known_hosts_file())
            .map_err(|e| e.to_string())?;
        let conn_history = ConnHistory::load(&paths).unwrap_or_default();
        let plugins = Store::new(&paths.plugins_dir()).map_err(|e| e.to_string())?;
        let (tx, rx) = unbounded_channel();
        let (ptx, prx) = unbounded_channel();
        let (keys, key_problem) = match keybindings::resolve(&config.keybindings) {
            Ok(k) => (k, None),
            Err(e) => (
                keybindings::resolve(&BTreeMap::new()).unwrap_or_default(),
                Some(format!("invalid key bindings, defaults used: {e}")),
            ),
        };
        let mut app = Self {
            rt,
            paths,
            config,
            inventory,
            vault: None,
            known,
            conn_history,
            conns: HashMap::new(),
            screen: Screen::Servers,
            sel: 0,
            search: String::new(),
            searching: false,
            modal: Modal::None,
            notices: Vec::new(),
            themes: Vec::new(),
            theme_sel: 0,
            active: None,
            quit: false,
            list_area: Rect::default(),
            split_x: 0,
            dragging_split: false,
            term_area: Rect::default(),
            tab_hits: Vec::new(),
            alerting: HashSet::new(),
            transfers: BTreeMap::new(),
            tree_cancels: BTreeMap::new(),
            transfer_notes: BTreeMap::new(),
            last_report: None,
            audit: std::sync::Mutex::new(audit_log),
            pending_tool: None,
            last_rows: Vec::new(),
            tunnels: BTreeMap::new(),
            recorders: HashMap::new(),
            replay: None,
            alerts: Default::default(),
            task_runs: HashMap::new(),
            last_tick: 0,
            transfer_slots: Arc::new(tokio::sync::Semaphore::new(2)),
            frozen: false,
            pending_host_retry: None,
            keys,
            reconnects: HashMap::new(),
            compare_view: false,
            admin: crate::admin::AdminState::default(),
            plugins,
            plugin_handles: HashMap::new(),
            plugin_ui: PluginUi {
                commands: vec![],
                views: BTreeMap::new(),
                panels: BTreeMap::new(),
                actions: vec![],
                status: BTreeMap::new(),
                overrides: BTreeMap::new(),
                sftp_actions: vec![],
                admin_tools: vec![],
                exposed: vec![],
            },
            plugin_calls_tx: ptx,
            plugin_calls_rx: prx,
            plugin_sel: 0,
            plugin_view_catalog: false,
            offers: vec![],
            offer_sel: 0,
            catalog_errors: vec![],
            catalog_loading: false,
            settings_sel: 0,
            views_sel: 0,
            dirty: true,
            plugin_cache: Vec::new(),
            pending_dialog: None,
            ask_answer: None,
            text_queue: VecDeque::new(),
            pending_write: None,
            maker: None,
            preview_theme: None,
            announced: HashMap::new(),
            ext_view: false,
            starting: HashSet::new(),
            pending_events: HashMap::new(),
            pending_edit: None,
            tx,
            rx,
        };
        if let Some(p) = key_problem {
            app.notify(p, true);
        }
        app.reload_themes();
        app.refresh_plugin_cache();
        app.start_plugins();
        if app.config.first_run {
            app.modal = Modal::Info(WELCOME.to_string());
            app.config.first_run = false;
            app.save_config();
        }
        Ok(app)
    }

    pub fn notify(&mut self, text: impl Into<String>, error: bool) {
        let text = text.into();
        if error && self.config.system_notifications {
            crate::settings::system_notify("Tersh", &text);
        }
        self.notices.push(Notice {
            at: Instant::now(),
            text,
            error,
        });
        if self.notices.len() > 100 {
            self.notices.remove(0);
        }
    }

    pub fn save_config(&mut self) {
        if self.frozen {
            return;
        }
        if let Err(e) = self.config.save(&self.paths) {
            self.notify(format!("cannot save settings: {e}"), true);
        }
    }

    pub fn save_inventory(&mut self) {
        if self.frozen {
            return;
        }
        if let Err(e) = self.inventory.save(&self.paths) {
            self.notify(format!("cannot save servers: {e}"), true);
        }
    }

    pub fn reload_themes(&mut self) {
        let mut v = Theme::builtin();
        if let Ok(rd) = std::fs::read_dir(self.paths.themes_dir()) {
            for e in rd.flatten() {
                if e.path().extension().is_some_and(|x| x == "toml") {
                    if let Ok(t) = Theme::load(&e.path()) {
                        if t.check_compat(VERSION).is_ok() && !v.iter().any(|x| x.name == t.name) {
                            v.push(t);
                        }
                    }
                }
            }
        }
        self.theme_sel = v
            .iter()
            .position(|t| t.name == self.config.theme)
            .unwrap_or(0);
        self.themes = v;
    }

    pub fn current_theme(&self) -> Theme {
        // A theme being edited, or previewed by a plugin, is shown live.
        if let Some(m) = &self.maker {
            return m.theme.clone();
        }
        if let Some(t) = &self.preview_theme {
            return t.clone();
        }
        self.themes
            .iter()
            .find(|t| t.name == self.config.theme)
            .cloned()
            .unwrap_or_else(|| Theme::builtin().remove(0))
    }

    pub fn tx(&self) -> UnboundedSender<Ev> {
        self.tx.clone()
    }

    /// Servers of the active workspace (or all), filtered by the search text.
    pub fn visible(&self) -> Vec<Server> {
        let ws: Option<&Workspace> = self
            .config
            .active_workspace
            .as_ref()
            .and_then(|n| self.inventory.workspaces.iter().find(|w| &w.name == n));
        let mut v: Vec<Server> = self
            .inventory
            .search(&self.search)
            .into_iter()
            .filter(|s| ws.is_none_or(|w| w.servers.contains(&s.id)))
            .cloned()
            .collect();
        v.sort_by(|a, b| {
            b.favorite
                .cmp(&a.favorite)
                .then(a.group.cmp(&b.group))
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        v
    }

    pub fn selected(&self) -> Option<Server> {
        self.visible().get(self.sel).cloned()
    }

    pub fn clamp_sel(&mut self) {
        let n = self.visible().len();
        if n == 0 {
            self.sel = 0
        } else if self.sel >= n {
            self.sel = n - 1
        }
    }

    pub fn active_conn(&self) -> Option<&Conn> {
        self.active.as_ref().and_then(|i| self.conns.get(i))
    }

    /// Runs a remote command in the background and turns the result into an event.
    pub fn exec_bg(
        &self,
        id: &str,
        cmd: String,
        timeout: u64,
        f: impl FnOnce(Result<ExecOutput, SshError>) -> Ev + Send + 'static,
    ) {
        let Some(c) = self.conns.get(id) else { return };
        let (session, tx) = (c.session.clone(), self.tx.clone());
        self.rt.spawn(async move {
            let _ = tx.send(f(session.exec(&cmd, timeout).await));
        });
    }

    pub fn goto(&mut self, s: Screen) {
        self.screen = s;
        self.dirty = true;
        if s == Screen::Plugins {
            self.refresh_plugin_cache();
        }
        match s {
            Screen::Admin => self.admin_enter(),
            Screen::Plugins
                if self.plugin_view_catalog && self.offers.is_empty() && !self.catalog_loading =>
            {
                self.catalog_refresh()
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------- events

    pub fn drain_events(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            self.dirty = true;
            self.on_event(ev);
        }
        while let Ok(call) = self.plugin_calls_rx.try_recv() {
            self.dirty = true;
            self.on_plugin_call(call);
        }
        self.tick();
    }

    fn on_event(&mut self, ev: Ev) {
        match ev {
            Ev::Connected(id, session) => self.on_connected(id, session),
            Ev::ConnectFailed(id, err) => self.on_connect_failed(id, err),
            Ev::Metrics(id, snap) => self.on_metrics(id, snap),
            Ev::MetricsErr(id, msg) => {
                if let Some(c) = self.conns.get_mut(&id) {
                    c.live.error = Some(msg);
                }
            }
            Ev::Disconnected(id) => self.on_lost(id),
            Ev::Reconnect(id) => {
                if self.conns.contains_key(&id)
                    || !self.inventory.get(&id).is_some_and(|s| s.auto_reconnect)
                {
                    return;
                }
                self.start_connect(&id);
            }
            Ev::ShellReady(id, tx) => {
                if let Some(s) = self.conns.get_mut(&id).and_then(|c| c.shell.as_mut()) {
                    s.tx = Some(tx);
                }
            }
            Ev::ShellData(id, bytes) => {
                if let Some(r) = self.recorders.get_mut(&id) {
                    if !r.output(&bytes) {
                        self.recorders.remove(&id);
                        self.notify("recording stopped: size limit or disk error", true);
                    }
                }
                if let Some(s) = self.conns.get_mut(&id).and_then(|c| c.shell.as_mut()) {
                    s.parser.process(&bytes);
                }
            }
            Ev::ShellClosed(id) => {
                if let Some(s) = self.conns.get_mut(&id).and_then(|c| c.shell.as_mut()) {
                    s.closed = true;
                    s.tx = None;
                }
            }
            Ev::SftpReady(id, session, cwd, entries) => {
                if let Some(c) = self.conns.get_mut(&id) {
                    c.sftp_opening = false;
                    c.sftp = Some(SftpState {
                        session,
                        cwd,
                        entries,
                        sel: 0,
                    });
                }
            }
            Ev::SftpListed(id, cwd, entries) => {
                if let Some(s) = self.conns.get_mut(&id).and_then(|c| c.sftp.as_mut()) {
                    s.cwd = cwd;
                    s.entries = entries;
                    s.sel = 0;
                }
            }
            Ev::SftpErr(id, msg) => {
                if let Some(c) = self.conns.get_mut(&id) {
                    c.sftp_opening = false;
                }
                self.notify(format!("SFTP: {msg}"), true);
            }
            Ev::Progress(label, d, t) => {
                self.transfers.insert(label, (d, t));
            }
            Ev::TreeNote(label, note) => {
                self.transfer_notes.insert(label, note);
            }
            Ev::TreeDone(label, report) => self.on_tree_done(label, report),
            Ev::Runbook(name, rows, scheduled) => self.on_runbook(name, rows, scheduled),
            Ev::SyncPlanned(id, job, plan, mirror) => self.on_sync_planned(id, job, plan, mirror),
            Ev::SyncDone(label, o) => self.on_sync_done(label, o),
            Ev::TunnelUp(id, t) => self.on_tunnel_up(id, t),
            Ev::TransferDone(label, res) => {
                self.transfer_finished(&label);
                match res {
                    Ok(n) => self.notify(
                        format!(
                            "{label}: done{}",
                            if n > 0 {
                                format!(" ({})", util::human_bytes(n as f64))
                            } else {
                                String::new()
                            }
                        ),
                        false,
                    ),
                    Err(e) => self.notify(format!("{label}: {e}"), true),
                }
                if let Some(id) = self.active.clone() {
                    self.sftp_refresh(&id);
                }
            }
            Ev::AdminCaps(id, caps) => {
                self.admin.caps.insert(id, caps);
                self.admin_load();
            }
            Ev::AdminTable(id, m, t) => self.admin_table(id, m, t),
            Ev::AdminOutput(id, title, text) => self.admin_output(id, title, text),
            Ev::AgentInfo(id, text) => {
                self.admin.agent_text.insert(id, text);
            }
            Ev::AgentSamples(id, samples) => self.on_agent_samples(id, samples),
            Ev::Text(title, lines) => {
                self.modal = Modal::Text {
                    title,
                    lines,
                    scroll: 0,
                }
            }
            Ev::EditReady(id, remote, local) => self.pending_edit = Some((id, remote, local)),
            Ev::Catalog(offers, errors) => {
                self.catalog_loading = false;
                self.offers = offers;
                self.catalog_errors = errors;
                self.offer_sel = 0;
            }
            Ev::PreviewReady(i, res) => match res {
                Ok(p) => {
                    self.modal = Modal::InstallPreview {
                        offer: i,
                        preview: p,
                    }
                }
                Err(e) => self.notify(format!("preview failed: {e}"), true),
            },
            Ev::CatalogDone(res) => {
                match res {
                    Ok(m) => self.notify(m, false),
                    Err(e) => self.notify(e, true),
                }
                self.reload_themes();
                self.catalog_refresh();
            }
            Ev::PluginStarted(id, h) => {
                self.starting.remove(&id);
                if !tersh_plugins::is_lazy(&id) {
                    self.notify(format!("plugin '{id}' started"), false);
                }
                // Commands issued while the plugin was starting.
                for (name, data) in self.pending_events.remove(&id).unwrap_or_default() {
                    h.send_direct(&name, data);
                }
                self.plugin_handles.insert(id, h);
            }
            Ev::PluginFailed(id, e) => {
                self.starting.remove(&id);
                self.pending_events.remove(&id);
                self.notify(format!("plugin '{id}': {e}"), true);
            }
            Ev::Devices(d) => self.on_devices(d),
            Ev::AgentExt(id, e) => {
                if let Some(c) = self.conns.get_mut(&id) {
                    c.agent_ext = Some(e);
                }
            }
            Ev::Notice(t, e) => self.notify(t, e),
        }
    }

    fn on_connected(&mut self, id: String, session: Arc<Session>) {
        let Some(server) = self.inventory.get(&id).cloned() else {
            return;
        };
        self.reconnects.remove(&id);
        self.conn_history.record(&id, &server.name, true, None);
        let _ = self.conn_history.save(&self.paths);
        let task = self.spawn_metrics(&id, session.clone(), server.refresh_secs, false);
        let live = Live {
            snap: None,
            derived: Derived::default(),
            history: History::new(self.config.graph_history_points),
            error: None,
            task,
        };
        self.notify(format!("connected to {}", server.name), false);
        self.conns.insert(
            id.clone(),
            Conn {
                server: server.clone(),
                session,
                live,
                shell: None,
                sftp: None,
                sftp_opening: false,
                agent: false,
                agent_ext: None,
            },
        );
        self.active = Some(id.clone());
        self.goto(Screen::Dashboard);
        self.agent_probe(&id);
        self.audit("connect", &server.name, &server.address());
        self.auto_tunnels(&id);
        self.plugin_event(
            "server_connected",
            serde_json::json!({ "id": id, "name": server.name }),
        );
    }

    fn on_connect_failed(&mut self, id: String, err: SshError) {
        let name = self
            .inventory
            .get(&id)
            .map(|s| s.name.clone())
            .unwrap_or_default();
        match err {
            SshError::HostKeyUnknown {
                host,
                port,
                algo,
                fingerprint,
            } => {
                self.pending_host_retry = Some(id);
                self.modal = Modal::HostKey {
                    host,
                    port,
                    algo,
                    fingerprint,
                    stored: None,
                };
            }
            SshError::HostKeyChanged {
                host,
                port,
                algo,
                fingerprint,
                stored,
            } => {
                self.conn_history
                    .record(&id, &name, false, Some("host key changed".into()));
                let _ = self.conn_history.save(&self.paths);
                self.pending_host_retry = Some(id);
                self.modal = Modal::HostKey {
                    host,
                    port,
                    algo,
                    fingerprint,
                    stored: Some(stored),
                };
            }
            other => {
                self.conn_history
                    .record(&id, &name, false, Some(other.to_string()));
                let _ = self.conn_history.save(&self.paths);
                self.notify(format!("{name}: {other}"), true);
                self.schedule_reconnect(&id);
            }
        }
    }

    /// A connection was lost: clean up, then retry with backoff when enabled.
    fn on_lost(&mut self, id: String) {
        self.forget_connection(&id);
        if let Some(c) = self.conns.remove(&id) {
            self.audit("connection-lost", &c.server.name, "");
            c.live.task.abort();
            self.notify(format!("{} disconnected", c.server.name), true);
            self.plugin_event(
                "server_disconnected",
                serde_json::json!({ "id": id, "name": c.server.name }),
            );
        }
        if self.active.as_deref() == Some(&id) {
            self.active = None;
        }
        self.schedule_reconnect(&id);
    }

    fn schedule_reconnect(&mut self, id: &str) {
        let Some(s) = self.inventory.get(id).cloned() else {
            return;
        };
        if !s.auto_reconnect {
            return;
        }
        let n = {
            let e = self.reconnects.entry(id.to_string()).or_insert(0);
            *e += 1;
            *e
        };
        if n > 10 {
            self.reconnects.remove(id);
            self.notify(
                format!("{}: giving up automatic reconnection", s.name),
                true,
            );
            return;
        }
        let delay = (5u64 << (n - 1).min(4)).min(60);
        self.notify(
            format!("{}: reconnecting in {delay}s (attempt {n}/10)", s.name),
            false,
        );
        let (tx, id) = (self.tx.clone(), id.to_string());
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(delay)).await;
            let _ = tx.send(Ev::Reconnect(id));
        });
    }

    fn on_metrics(&mut self, id: String, snap: Snapshot) {
        let rules = self.config.alerts.clone();
        let Some(c) = self.conns.get_mut(&id) else {
            return;
        };
        let dt = c.server.refresh_secs as f64;
        let derived = metrics::derive(c.live.snap.as_ref(), &snap, dt);
        c.live.history.push(&derived);
        let (name, group) = (c.server.name.clone(), c.server.group.clone());
        let changes = self.alerts.update(
            &id,
            group.as_deref(),
            &rules,
            &derived,
            &snap,
            tersh_core::history::now(),
        );
        c.live.derived = derived;
        c.live.snap = Some(snap);
        c.live.error = None;
        for change in changes {
            let text = match change {
                alerts::Change::Fired(a, critical) => {
                    self.alerting.insert((id.clone(), a.metric));
                    self.plugin_event("alert", serde_json::json!({ "server": name, "metric": format!("{:?}", a.metric), "value": a.value }));
                    format!(
                        "{} {name}: {:?} at {:.0} (threshold {:.0})",
                        if critical { "CRITICAL" } else { "WARNING" },
                        a.metric,
                        a.value,
                        a.threshold
                    )
                }
                alerts::Change::Resolved(metric) => {
                    self.alerting.remove(&(id.clone(), metric));
                    format!("resolved {name}: {metric:?}")
                }
            };
            self.audit("alert", &name, &text);
            self.send_webhooks(&text);
            self.notify(text, true);
        }
    }

    /// Polls one server. With the Tersh agent, one cheap `query 1` returns rich data;
    /// otherwise one read-only probe command is used.
    pub fn spawn_metrics(
        &self,
        id: &str,
        session: Arc<Session>,
        refresh: u64,
        agent: bool,
    ) -> JoinHandle<()> {
        let tx = self.tx.clone();
        let id = id.to_string();
        self.rt.spawn(async move {
            loop {
                let mut sampled = false;
                if agent {
                    if let Ok(o) = session.exec(&tersh_core::agent::cmd_query(1), 10).await {
                        if let Some(sample) = tersh_core::agent::parse_samples(&o.stdout)
                            .into_iter()
                            .next()
                        {
                            if tx.send(Ev::Metrics(id.clone(), sample.snap)).is_err() {
                                break;
                            }
                            if let Some(ext) = sample.ext {
                                let _ = tx.send(Ev::AgentExt(id.clone(), ext));
                            }
                            sampled = true;
                        }
                    }
                }
                if !sampled {
                    match session.exec(metrics::PROBE_COMMAND, 15).await {
                        Ok(o) => {
                            if tx
                                .send(Ev::Metrics(id.clone(), metrics::parse(&o.stdout)))
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(Ev::MetricsErr(id.clone(), e.to_string()));
                            if session.is_closed() {
                                let _ = tx.send(Ev::Disconnected(id.clone()));
                                break;
                            }
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(refresh.max(1))).await;
            }
        })
    }

    // ------------------------------------------------------------ connection

    fn needs_vault(server: &Server) -> bool {
        matches!(&server.auth, Auth::Password { .. })
            || matches!(
                &server.auth,
                Auth::Key {
                    passphrase_secret: Some(_),
                    ..
                }
            )
            || matches!(
                &server.auth,
                Auth::Certificate {
                    passphrase_secret: Some(_),
                    ..
                }
            )
    }

    /// TPM first, then the OS keystore. Returns true when the vault is open.
    pub(crate) fn try_auto_unlock(&mut self) -> bool {
        if !Vault::exists(&self.paths.vault_file()) {
            return false;
        }
        let mut candidates: Vec<String> = Vec::new();
        if self.config.tpm && tpm::has_sealed(&self.paths.data_dir) {
            if let Ok(p) = tpm::unseal(&self.paths.data_dir) {
                candidates.push(p);
            }
        }
        if self.config.keystore {
            if let Ok(Some(p)) = keystore::load_passphrase() {
                candidates.push(p);
            }
        }
        for p in candidates {
            if let Ok(v) = Vault::open(&self.paths.vault_file(), &p) {
                self.vault = Some(v);
                return true;
            }
        }
        false
    }

    fn remember_passphrase(&mut self, pass: &str) {
        if self.config.tpm {
            match tpm::seal(&self.paths.data_dir, pass) {
                Ok(()) => self.notify("vault passphrase sealed with the TPM", false),
                Err(e) => self.notify(format!("TPM: {e}"), true),
            }
        }
        if self.config.keystore {
            match keystore::store_passphrase(pass) {
                Ok(()) => self.notify("vault passphrase saved in the OS keystore", false),
                Err(e) => self.notify(e.to_string(), true),
            }
        }
    }

    pub fn start_connect(&mut self, id: &str) {
        let Some(server) = self.inventory.get(id).cloned() else {
            return;
        };
        if self.conns.contains_key(id) {
            self.active = Some(id.to_string());
            self.notify(
                format!(
                    "{} is already connected. Press s to disconnect it.",
                    server.name
                ),
                false,
            );
            self.goto(Screen::Dashboard);
            return;
        }
        let chain = match self.inventory.jump_chain(&server) {
            Ok(c) => c,
            Err(e) => return self.notify(e.to_string(), true),
        };
        let locked = Self::needs_vault(&server) || chain.iter().any(Self::needs_vault);
        if locked && self.vault.is_none() && !self.try_auto_unlock() {
            if self.reconnects.contains_key(id) {
                self.notify(
                    format!("{}: vault is locked, reconnect manually", server.name),
                    true,
                );
                self.reconnects.remove(id);
                return;
            }
            let create = !Vault::exists(&self.paths.vault_file());
            self.modal = Modal::Passphrase {
                create,
                input: String::new(),
                pending: Pending::Connect(id.to_string()),
            };
            return;
        }
        let hops: Vec<(Server, AuthSecrets)> = chain
            .into_iter()
            .chain(std::iter::once(server.clone()))
            .map(|s| {
                let secrets = self.secrets_for(&s);
                (s, secrets)
            })
            .collect();
        self.notify(format!("connecting to {}...", server.address()), false);
        let (known, tx) = (self.known.clone(), self.tx.clone());
        self.rt.spawn(async move {
            let mut via = None;
            let mut result = Err(SshError::Connect("nothing to connect to".into()));
            for (hop, secrets) in &hops {
                if let Ok(s) = result {
                    via = Some(Arc::new(s));
                }
                result = Session::connect_via(via.clone(), hop, secrets, &known).await;
                if result.is_err() {
                    break;
                }
            }
            let ev = match result {
                Ok(s) => Ev::Connected(server.id.clone(), Arc::new(s)),
                Err(e) => Ev::ConnectFailed(server.id.clone(), e),
            };
            let _ = tx.send(ev);
        });
    }

    fn secrets_for(&self, server: &Server) -> AuthSecrets {
        let mut secrets = AuthSecrets::default();
        if let Some(v) = &self.vault {
            match &server.auth {
                Auth::Password { secret } => secrets.password = v.get(secret),
                Auth::Key {
                    passphrase_secret: Some(s),
                    ..
                }
                | Auth::Certificate {
                    passphrase_secret: Some(s),
                    ..
                } => secrets.key_passphrase = v.get(s),
                _ => {}
            }
        }
        secrets
    }

    pub fn disconnect(&mut self, id: &str) {
        self.reconnects.remove(id);
        self.forget_connection(id);
        if let Some(c) = self.conns.remove(id) {
            self.audit("disconnect", &c.server.name, "");
            c.live.task.abort();
            if let Some(tx) = c.shell.and_then(|s| s.tx) {
                let _ = tx.send(ShellCmd::Close);
            }
            let session = c.session;
            self.rt.spawn(async move {
                session.disconnect().await;
            });
            self.notify(format!("{} disconnected", c.server.name), false);
        }
        if self.active.as_deref() == Some(id) {
            self.active = None;
        }
    }

    pub fn shutdown(&mut self) {
        let ids: Vec<String> = self.conns.keys().cloned().collect();
        for id in ids {
            self.disconnect(&id);
        }
        for h in self.plugin_handles.values() {
            h.stop();
        }
    }

    fn finish_pending(&mut self, pending: Pending) {
        match pending {
            Pending::Connect(id) => self.start_connect(&id),
            Pending::Save(n) => self.save_new_server(*n),
            Pending::Unlock => self.notify("vault unlocked", false),
        }
    }

    pub(crate) fn save_new_server(&mut self, n: util::NewServer) {
        if !n.secrets.is_empty() {
            let Some(v) = self.vault.as_mut() else {
                self.notify("vault locked", true);
                return;
            };
            for (id, val) in &n.secrets {
                v.set(id, val);
            }
            if let Err(e) = v.save(&self.paths.vault_file()) {
                self.notify(format!("cannot save vault: {e}"), true);
                return;
            }
        }
        match self.inventory.add(n.server) {
            Ok(()) => {
                self.save_inventory();
                self.notify("server added", false);
            }
            Err(e) => self.notify(e.to_string(), true),
        }
    }

    // ----------------------------------------------------------------- input

    fn is(&self, k: &KeyEvent, action: &str) -> bool {
        match (key_spec_of(k), self.keys.get(action)) {
            (Some(a), Some(b)) => &a == b,
            _ => false,
        }
    }

    pub fn on_paste(&mut self, text: String) {
        self.dirty = true;
        // Pasted escape sequences could end the bracketed paste and be typed as commands.
        let text: String = text
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
            .collect();
        match &mut self.modal {
            Modal::Prompt { input, .. } => {
                input.push_str(text.trim());
                return;
            }
            Modal::Passphrase { input, .. } => {
                input.push_str(text.trim());
                return;
            }
            Modal::Form(f) => {
                let i = f.idx;
                f.values[i].push_str(text.trim());
                return;
            }
            Modal::None => {}
            _ => return,
        }
        match self.screen {
            Screen::Terminal => {
                if let Some(tx) = self
                    .active
                    .clone()
                    .and_then(|i| self.conns.get(&i))
                    .and_then(|c| c.shell.as_ref())
                    .and_then(|s| s.tx.clone())
                {
                    let _ = tx.send(ShellCmd::Data(
                        format!("\x1b[200~{text}\x1b[201~").into_bytes(),
                    ));
                }
            }
            Screen::Sftp => {
                // A file dropped on the terminal window arrives as a pasted path.
                let files: Vec<_> = dropped_paths(&text)
                    .into_iter()
                    .filter(|p| p.is_file() || p.is_dir())
                    .collect();
                if files.is_empty() {
                    self.notify("pasted text is not a file or folder path", true);
                } else {
                    for f in files {
                        self.upload_local(f);
                    }
                }
            }
            Screen::Admin => self.admin.input.push_str(text.trim()),
            _ => {}
        }
    }

    pub fn on_mouse(&mut self, m: MouseEvent) {
        self.dirty = true;
        if !self.config.mouse || !matches!(self.modal, Modal::None) {
            return;
        }
        let pos = (m.column, m.row).into();
        if self.screen == Screen::Terminal {
            self.terminal_mouse(m);
            return;
        }
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some((_, s)) = self.tab_hits.iter().find(|(r, _)| r.contains(pos)).cloned() {
                    self.goto(s);
                    return;
                }
                if self.screen == Screen::Servers {
                    if self.split_x > 0
                        && m.column.abs_diff(self.split_x) <= 1
                        && self.list_area.contains(pos)
                    {
                        self.dragging_split = true;
                        return;
                    }
                    if self.list_area.contains(pos) && m.column < self.split_x {
                        let row = (m.row - self.list_area.y).saturating_sub(1) as usize;
                        if row < self.visible().len() {
                            self.sel = row;
                        }
                    }
                }
            }
            MouseEventKind::Drag(MouseButton::Left) if self.dragging_split => {
                let total = self.list_area.width.max(1) as u32;
                let pct = ((m.column.saturating_sub(self.list_area.x)) as u32 * 100 / total) as u16;
                self.config.list_split_pct = pct.clamp(20, 80);
            }
            MouseEventKind::Up(MouseButton::Left) if self.dragging_split => {
                self.dragging_split = false;
                self.save_config();
            }
            MouseEventKind::ScrollDown => self.move_sel(1),
            MouseEventKind::ScrollUp => self.move_sel(-1),
            _ => {}
        }
    }

    pub fn move_sel(&mut self, d: i32) {
        if self.screen == Screen::Dashboard {
            self.cycle_active(d);
            return;
        }
        let n = match self.screen {
            Screen::Servers => self.visible().len(),
            Screen::Themes => self.themes.len(),
            Screen::Sftp => self
                .active_conn()
                .and_then(|c| c.sftp.as_ref())
                .map(|s| s.entries.len())
                .unwrap_or(0),
            Screen::Admin => self.admin_rows(),
            Screen::Plugins => {
                if self.plugin_view_catalog {
                    self.offers.len()
                } else {
                    self.plugin_cache.len()
                }
            }
            Screen::Settings => crate::settings::rows(self).len(),
            Screen::Views => self.plugin_ui.views.len(),
            _ => 0,
        };
        if n == 0 {
            return;
        }
        let clamp = |cur: usize| (cur as i32 + d).clamp(0, n as i32 - 1) as usize;
        match self.screen {
            Screen::Servers => self.sel = clamp(self.sel),
            Screen::Themes => self.theme_sel = clamp(self.theme_sel),
            Screen::Admin => self.admin.sel = clamp(self.admin.sel),
            Screen::Plugins => {
                if self.plugin_view_catalog {
                    self.offer_sel = clamp(self.offer_sel)
                } else {
                    self.plugin_sel = clamp(self.plugin_sel)
                }
            }
            Screen::Settings => self.settings_sel = clamp(self.settings_sel),
            Screen::Views => self.views_sel = clamp(self.views_sel),
            Screen::Sftp => {
                if let Some(s) = self
                    .active
                    .clone()
                    .and_then(|i| self.conns.get_mut(&i))
                    .and_then(|c| c.sftp.as_mut())
                {
                    s.sel = clamp(s.sel);
                }
            }
            _ => {}
        }
    }

    pub fn on_key(&mut self, k: KeyEvent) {
        self.dirty = true;
        self.on_key_inner(k);
        // A plugin waiting on a dialog gets its answer as soon as the dialog is gone.
        self.flush_dialog_reply();
        if self.screen == Screen::Plugins {
            self.refresh_plugin_cache();
        }
    }

    fn on_key_inner(&mut self, k: KeyEvent) {
        if k.kind == KeyEventKind::Release {
            return;
        }
        if !matches!(self.modal, Modal::None) {
            self.on_modal_key(k);
            return;
        }
        if self.searching {
            self.on_search_key(k);
            return;
        }
        if self.screen == Screen::Themes && self.maker.is_some() && !matches!(k.code, KeyCode::F(_))
        {
            self.maker_key(k);
            return;
        }
        // F9 and F10 stay with the shell in the terminal (htop, mc use them).
        let shell = self.screen == Screen::Terminal;
        match k.code {
            KeyCode::F(n @ 1..=8) => return self.goto(Screen::ALL[n as usize - 1]),
            KeyCode::F(9) if !shell => return self.goto(Screen::Views),
            KeyCode::F(10) if !shell => return self.open_actions(),
            // The palette is not reachable from the shell, recording must be.
            KeyCode::F(12) => return self.tool(crate::features::Tool::Record),
            _ => {}
        }
        if self.plugin_key(&k) {
            return;
        }
        if self.screen == Screen::Terminal {
            self.on_terminal_key(k);
            return;
        }
        if self.screen == Screen::Admin && self.admin_captures_input(&k) {
            self.admin_key(k);
            return;
        }
        if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
            self.quit = true;
            return;
        }
        if self.is(&k, "quit") {
            self.quit = true;
        } else if self.is(&k, "help") {
            self.modal = Modal::Help;
        } else if self.is(&k, "palette") {
            self.modal = Modal::Palette {
                input: String::new(),
                sel: 0,
            };
        } else if self.is(&k, "actions") {
            self.open_actions();
        } else if self.is(&k, "next_screen") {
            self.cycle_screen(1);
        } else if self.is(&k, "prev_screen") {
            self.cycle_screen(-1);
        } else if matches!(k.code, KeyCode::Down) || self.is(&k, "move_down") {
            self.move_sel(1);
        } else if matches!(k.code, KeyCode::Up) || self.is(&k, "move_up") {
            self.move_sel(-1);
        } else {
            match self.screen {
                Screen::Servers => self.servers_key(k),
                Screen::Dashboard => self.dashboard_key(k),
                Screen::Sftp => self.sftp_key(k),
                Screen::Admin => self.admin_key(k),
                Screen::Plugins => self.plugins_key(k),
                Screen::Themes => self.themes_key(k),
                Screen::Settings => self.settings_key(k),
                Screen::Terminal | Screen::Views => {}
            }
        }
    }

    fn cycle_screen(&mut self, d: i32) {
        let i = Screen::ALL
            .iter()
            .position(|s| *s == self.screen)
            .unwrap_or(0) as i32;
        self.goto(Screen::ALL[(i + d).rem_euclid(Screen::ALL.len() as i32) as usize]);
    }

    fn on_search_key(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Esc => {
                self.searching = false;
                self.search.clear();
            }
            KeyCode::Enter => self.searching = false,
            KeyCode::Backspace => {
                self.search.pop();
            }
            KeyCode::Char(c) => self.search.push(c),
            _ => {}
        }
        self.clamp_sel();
    }

    pub fn open_add_form(&mut self) {
        self.modal = Modal::Form(Form {
            labels: vec!["Name", "Host", "User", "Port (22)", "Group (optional)"],
            values: vec![
                String::new(),
                String::new(),
                std::env::var("USER")
                    .or_else(|_| std::env::var("USERNAME"))
                    .unwrap_or_default(),
                String::new(),
                String::new(),
            ],
            idx: 0,
        });
    }

    fn servers_key(&mut self, k: KeyEvent) {
        let sel = self.selected();
        if self.is(&k, "search") {
            self.searching = true;
            return;
        }
        if self.is(&k, "add_server") {
            self.open_add_form();
            return;
        }
        if self.is(&k, "connect") {
            if let Some(s) = sel {
                self.start_connect(&s.id);
            }
            return;
        }
        match k.code {
            KeyCode::Char('i') => self.import_ssh_config(),
            KeyCode::Char('s') => {
                if let Some(s) = sel {
                    if self.conns.contains_key(&s.id) {
                        self.disconnect(&s.id);
                    } else {
                        self.notify(format!("{} is not connected", s.name), false);
                    }
                }
            }
            KeyCode::Char('f') => {
                if let Some(s) = sel {
                    if let Some(x) = self.inventory.servers.iter_mut().find(|x| x.id == s.id) {
                        x.favorite = !x.favorite;
                    }
                    self.save_inventory();
                }
            }
            KeyCode::Char('r') => {
                if let Some(s) = sel {
                    let on = !s.auto_reconnect;
                    if let Some(x) = self.inventory.servers.iter_mut().find(|x| x.id == s.id) {
                        x.auto_reconnect = on;
                    }
                    self.save_inventory();
                    self.notify(
                        format!(
                            "auto-reconnect {} for {}",
                            if on { "on" } else { "off" },
                            s.name
                        ),
                        false,
                    );
                }
            }
            KeyCode::Char('d') => {
                if let Some(s) = sel {
                    self.modal = Modal::Confirm {
                        text: format!("Delete server '{}'? Press y to confirm.", s.name),
                        action: ConfirmAction::DeleteServer(s.id),
                    };
                }
            }
            KeyCode::Char('o') => {
                if let Some(s) = sel {
                    self.open_tool(&s.id, Screen::Sftp);
                }
            }
            KeyCode::Char('t') => {
                if let Some(s) = sel {
                    self.open_tool(&s.id, Screen::Terminal);
                }
            }
            KeyCode::Char('m') => {
                if let Some(s) = sel {
                    self.open_tool(&s.id, Screen::Admin);
                }
            }
            KeyCode::Char('h') => self.show_history(),
            KeyCode::Char('D') => self.start_discovery(None),
            KeyCode::Char('w') => self.open_workspaces(),
            KeyCode::Char('W') => self.toggle_in_workspace(),
            KeyCode::Char('<') => {
                self.config.list_split_pct = self.config.list_split_pct.saturating_sub(5).max(20);
                self.save_config();
            }
            KeyCode::Char('>') => {
                self.config.list_split_pct = (self.config.list_split_pct + 5).min(80);
                self.save_config();
            }
            _ => {}
        }
    }

    pub fn open_tool(&mut self, id: &str, screen: Screen) {
        if !self.conns.contains_key(id) {
            self.notify("connect to the server first (Enter)", true);
            return;
        }
        self.active = Some(id.to_string());
        self.goto(screen);
        match screen {
            Screen::Sftp => self.sftp_open(id),
            Screen::Terminal => self.terminal_open(id),
            _ => {}
        }
    }

    fn import_ssh_config(&mut self) {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
        let Some(file) = home.map(|h| Path::new(&h).join(".ssh").join("config")) else {
            self.notify("cannot locate home directory", true);
            return;
        };
        let text = match std::fs::read_to_string(&file) {
            Ok(t) => t,
            Err(e) => {
                self.notify(format!("cannot read {}: {e}", file.display()), true);
                return;
            }
        };
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_else(|_| "root".into());
        let found = ssh_config::parse(&text, &user);
        let total = found.len();
        let added = found
            .into_iter()
            .filter(|s| self.inventory.add(s.clone()).is_ok())
            .count();
        self.save_inventory();
        self.notify(
            format!("imported {added} of {total} hosts from ssh config"),
            false,
        );
    }

    fn show_history(&mut self) {
        let lines: Vec<String> = self
            .conn_history
            .recent(30)
            .iter()
            .map(|e| {
                format!(
                    "{} {:<20} {:<10} {}",
                    if e.ok { "✔" } else { "✘" },
                    e.name,
                    util_time(e.at),
                    e.error.clone().unwrap_or_default()
                )
            })
            .collect();
        let lines = if lines.is_empty() {
            vec!["No connection yet.".to_string()]
        } else {
            lines
        };
        self.modal = Modal::Text {
            title: "Recent connections".into(),
            lines,
            scroll: 0,
        };
    }

    fn open_workspaces(&mut self) {
        let mut items = vec!["All servers".to_string()];
        items.extend(
            self.inventory
                .workspaces
                .iter()
                .map(|w| format!("{} ({} servers)", w.name, w.servers.len())),
        );
        items.push("+ New workspace...".into());
        let sel = self
            .config
            .active_workspace
            .as_ref()
            .and_then(|n| self.inventory.workspaces.iter().position(|w| &w.name == n))
            .map(|i| i + 1)
            .unwrap_or(0);
        self.modal = Modal::Choose {
            title: "Workspaces".into(),
            items,
            sel,
        };
    }

    fn toggle_in_workspace(&mut self) {
        let (Some(ws), Some(s)) = (self.config.active_workspace.clone(), self.selected()) else {
            self.notify("select a workspace first (w)", true);
            return;
        };
        if let Some(w) = self.inventory.workspaces.iter_mut().find(|w| w.name == ws) {
            if w.servers.contains(&s.id) {
                w.servers.retain(|x| x != &s.id);
            } else {
                w.servers.push(s.id.clone());
            }
        }
        self.save_inventory();
        self.clamp_sel();
        self.notify(format!("workspace '{ws}' updated"), false);
    }

    pub fn choose_workspace(&mut self, i: usize, count: usize) {
        if i == 0 {
            self.config.active_workspace = None;
        } else if i == count - 1 {
            self.modal = Modal::Prompt {
                title: "New workspace name".into(),
                input: String::new(),
                kind: PromptKind::NewWorkspace,
            };
            return;
        } else if let Some(w) = self.inventory.workspaces.get(i - 1).cloned() {
            self.config.active_workspace = Some(w.name.clone());
            if let Some(s) = w.screen.as_deref().and_then(Screen::from_slug) {
                self.goto(s);
            }
        }
        self.save_config();
        self.sel = 0;
    }

    fn dashboard_key(&mut self, k: KeyEvent) {
        if k.code == KeyCode::Char('x') {
            let has_agent = self.active_conn().is_some_and(|c| c.agent_ext.is_some());
            if !self.ext_view && !has_agent {
                self.notify(
                    "no agent data: install the Tersh agent in Admin (F5) > Agent",
                    false,
                );
                return;
            }
            self.ext_view = !self.ext_view;
            return;
        }
        if k.code == KeyCode::Char('s') {
            self.disconnect_active();
            return;
        }
        if k.code == KeyCode::Char('c') {
            self.compare_view = !self.compare_view;
            return;
        }
        if k.code == KeyCode::Char('n') {
            let ids: Vec<String> = {
                let mut v: Vec<&Conn> = self.conns.values().collect();
                v.sort_by(|a, b| a.server.name.cmp(&b.server.name));
                v.iter().map(|c| c.server.id.clone()).collect()
            };
            if ids.is_empty() {
                return;
            }
            let cur = self
                .active
                .as_ref()
                .and_then(|a| ids.iter().position(|i| i == a))
                .unwrap_or(0);
            self.active = Some(ids[(cur + 1) % ids.len()].clone());
            return;
        }
        let Some(id) = self.active.clone() else {
            return;
        };
        let delta: i64 = match k.code {
            KeyCode::Char('+') | KeyCode::Char('=') => 1,
            KeyCode::Char('-') => -1,
            _ => return,
        };
        let Some(srv) = self.inventory.servers.iter_mut().find(|s| s.id == id) else {
            return;
        };
        srv.refresh_secs = (srv.refresh_secs as i64 + delta).clamp(1, 3600) as u64;
        let refresh = srv.refresh_secs;
        self.save_inventory();
        if let Some((session, agent_mode)) =
            self.conns.get(&id).map(|c| (c.session.clone(), c.agent))
        {
            let task = self.spawn_metrics(&id, session, refresh, agent_mode);
            if let Some(c) = self.conns.get_mut(&id) {
                c.server.refresh_secs = refresh;
                c.live.task.abort();
                c.live.task = task;
            }
        }
        self.notify(format!("refresh every {refresh}s"), false);
    }

    fn themes_key(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Char('n') => {
                self.maker_open(None);
            }
            KeyCode::Char('m') => {
                let t = self.themes.get(self.theme_sel).cloned();
                self.maker_open(t);
            }
            KeyCode::Enter => {
                if let Some(t) = self.themes.get(self.theme_sel) {
                    self.config.theme = t.name.clone();
                    self.save_config();
                    self.notify("theme applied", false);
                }
            }
            KeyCode::Char('c') => {
                self.plugin_view_catalog = true;
                self.goto(Screen::Plugins);
            }
            KeyCode::Char('i') => {
                self.modal = Modal::Prompt {
                    title: "Theme file to import".into(),
                    input: String::new(),
                    kind: PromptKind::ImportTheme,
                }
            }
            KeyCode::Char('e') => {
                self.modal = Modal::Prompt {
                    title: "Export current theme to file".into(),
                    input: "tersh-theme.toml".into(),
                    kind: PromptKind::ExportTheme,
                }
            }
            KeyCode::Char('x') => {
                if let Some(t) = self.themes.get(self.theme_sel).cloned() {
                    if Theme::builtin().iter().any(|b| b.name == t.name) {
                        self.notify("built-in themes cannot be removed", true);
                        return;
                    }
                    // Installed themes are stored as <id>.toml; find the file holding this theme.
                    if let Ok(rd) = std::fs::read_dir(self.paths.themes_dir()) {
                        for e in rd.flatten() {
                            if Theme::load(&e.path()).is_ok_and(|x| x.name == t.name) {
                                let _ = std::fs::remove_file(e.path());
                            }
                        }
                    }
                    if self.config.theme == t.name {
                        self.config.theme = "tersh-dark".into();
                        self.save_config();
                    }
                    self.reload_themes();
                    self.notify("theme removed", false);
                }
            }
            _ => {}
        }
    }

    // -------------------------------------------------------------- terminal

    pub fn terminal_open(&mut self, id: &str) {
        let Some(c) = self.conns.get_mut(id) else {
            return;
        };
        if c.shell.as_ref().is_some_and(|s| !s.closed) {
            return;
        }
        let size = (24u16, 80u16);
        c.shell = Some(ShellState {
            parser: vt100::Parser::new(size.0, size.1, 3000),
            tx: None,
            size,
            closed: false,
            sel: None,
        });
        let (session, tx, id) = (c.session.clone(), self.tx.clone(), id.to_string());
        self.rt.spawn(async move {
            match session.start_shell(size.1, size.0).await {
                Ok((cmd, mut rx)) => {
                    let _ = tx.send(Ev::ShellReady(id.clone(), cmd));
                    while let Some(ev) = rx.recv().await {
                        let out = match ev {
                            ShellEvent::Data(b) => Ev::ShellData(id.clone(), b),
                            ShellEvent::Closed => Ev::ShellClosed(id.clone()),
                        };
                        let closed = matches!(out, Ev::ShellClosed(_));
                        if tx.send(out).is_err() || closed {
                            break;
                        }
                    }
                }
                Err(e) => {
                    let _ = tx.send(Ev::SftpErr(id.clone(), format!("shell: {e}")));
                    let _ = tx.send(Ev::ShellClosed(id));
                }
            }
        });
    }

    fn on_terminal_key(&mut self, k: KeyEvent) {
        let Some(id) = self.active.clone() else {
            self.goto(Screen::Servers);
            return;
        };
        let closed = self
            .conns
            .get(&id)
            .map(|c| c.shell.as_ref().is_none_or(|s| s.closed))
            .unwrap_or(false);
        if closed {
            if k.code == KeyCode::Enter {
                self.terminal_open(&id);
            } else if k.code == KeyCode::Esc {
                self.goto(Screen::Servers);
            }
            return;
        }
        // Local scrollback: Shift+PageUp / Shift+PageDown.
        if let Some(s) = self.conns.get_mut(&id).and_then(|c| c.shell.as_mut()) {
            if k.modifiers.contains(KeyModifiers::SHIFT)
                && matches!(k.code, KeyCode::PageUp | KeyCode::PageDown)
            {
                let cur = s.parser.screen().scrollback();
                let page = s.size.0 as usize / 2;
                s.parser
                    .screen_mut()
                    .set_scrollback(if k.code == KeyCode::PageUp {
                        cur + page
                    } else {
                        cur.saturating_sub(page)
                    });
                return;
            }
            s.parser.screen_mut().set_scrollback(0);
            s.sel = None;
        }
        if let (Some(bytes), Some(tx)) = (
            term::key_to_bytes(&k),
            self.conns
                .get(&id)
                .and_then(|c| c.shell.as_ref())
                .and_then(|s| s.tx.clone()),
        ) {
            let _ = tx.send(ShellCmd::Data(bytes));
        }
    }

    fn terminal_mouse(&mut self, m: MouseEvent) {
        let a = self.term_area;
        let Some(id) = self.active.clone() else {
            return;
        };
        if let MouseEventKind::Down(MouseButton::Left) = m.kind {
            if let Some((_, s)) = self
                .tab_hits
                .iter()
                .find(|(r, _)| r.contains((m.column, m.row).into()))
                .cloned()
            {
                self.goto(s);
                return;
            }
        }
        let cell = |m: &MouseEvent| {
            (
                m.row.saturating_sub(a.y).min(a.height.saturating_sub(1)),
                m.column.saturating_sub(a.x).min(a.width.saturating_sub(1)),
            )
        };
        let Some(s) = self.conns.get_mut(&id).and_then(|c| c.shell.as_mut()) else {
            return;
        };
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) if a.contains((m.column, m.row).into()) => {
                let c = cell(&m);
                s.sel = Some((c, c));
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some((st, _)) = s.sel {
                    s.sel = Some((st, cell(&m)));
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                if let Some((st, en)) = s.sel {
                    let (a1, b1) = if (st.0, st.1) <= (en.0, en.1) {
                        (st, en)
                    } else {
                        (en, st)
                    };
                    let text = s
                        .parser
                        .screen()
                        .contents_between(a1.0, a1.1, b1.0, b1.1 + 1);
                    if !text.trim().is_empty() {
                        copy_to_clipboard(&text);
                        self.notify("copied to clipboard", false);
                    }
                }
            }
            MouseEventKind::ScrollUp => {
                let c = s.parser.screen().scrollback();
                s.parser.screen_mut().set_scrollback(c + 3);
            }
            MouseEventKind::ScrollDown => {
                let c = s.parser.screen().scrollback();
                s.parser.screen_mut().set_scrollback(c.saturating_sub(3));
            }
            _ => {}
        }
    }

    /// Keeps the remote PTY and the local screen model in sync with the pane.
    pub fn sync_terminal_size(&mut self, cols: u16, rows: u16) {
        let Some(id) = self.active.clone() else {
            return;
        };
        if let Some(s) = self.conns.get_mut(&id).and_then(|c| c.shell.as_mut()) {
            if (rows, cols) != s.size && rows > 0 && cols > 0 {
                s.size = (rows, cols);
                s.parser.screen_mut().set_size(rows, cols);
                if let Some(tx) = &s.tx {
                    let _ = tx.send(ShellCmd::Resize(cols, rows));
                }
            }
        }
    }

    // ----------------------------------------------------------------- modal

    fn on_modal_key(&mut self, k: KeyEvent) {
        let modal = std::mem::replace(&mut self.modal, Modal::None);
        match modal {
            Modal::None | Modal::Info(_) | Modal::Help => {}
            Modal::Text {
                title,
                lines,
                mut scroll,
            } => match k.code {
                KeyCode::Down | KeyCode::Char('j') => {
                    scroll = (scroll + 1).min(lines.len().saturating_sub(1));
                    self.modal = Modal::Text {
                        title,
                        lines,
                        scroll,
                    };
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    scroll = scroll.saturating_sub(1);
                    self.modal = Modal::Text {
                        title,
                        lines,
                        scroll,
                    };
                }
                KeyCode::PageDown => {
                    scroll = (scroll + 10).min(lines.len().saturating_sub(1));
                    self.modal = Modal::Text {
                        title,
                        lines,
                        scroll,
                    };
                }
                KeyCode::PageUp => {
                    scroll = scroll.saturating_sub(10);
                    self.modal = Modal::Text {
                        title,
                        lines,
                        scroll,
                    };
                }
                _ => {}
            },
            Modal::Form(mut f) => match k.code {
                KeyCode::Esc => {}
                KeyCode::Tab | KeyCode::Down => {
                    f.idx = (f.idx + 1) % f.values.len();
                    self.modal = Modal::Form(f);
                }
                KeyCode::BackTab | KeyCode::Up => {
                    f.idx = (f.idx + f.values.len() - 1) % f.values.len();
                    self.modal = Modal::Form(f);
                }
                KeyCode::Backspace => {
                    f.values[f.idx].pop();
                    self.modal = Modal::Form(f);
                }
                KeyCode::Char(c) => {
                    f.values[f.idx].push(c);
                    self.modal = Modal::Form(f);
                }
                KeyCode::Enter if f.idx + 1 < f.values.len() => {
                    f.idx += 1;
                    self.modal = Modal::Form(f);
                }
                KeyCode::Enter => self.submit_form(f),
                _ => self.modal = Modal::Form(f),
            },
            Modal::Passphrase {
                create,
                mut input,
                pending,
            } => match k.code {
                KeyCode::Esc => {}
                KeyCode::Backspace => {
                    input.pop();
                    self.modal = Modal::Passphrase {
                        create,
                        input,
                        pending,
                    };
                }
                KeyCode::Char(c) => {
                    input.push(c);
                    self.modal = Modal::Passphrase {
                        create,
                        input,
                        pending,
                    };
                }
                KeyCode::Enter => {
                    let res = if create {
                        Vault::create(&input)
                    } else {
                        Vault::open(&self.paths.vault_file(), &input)
                    };
                    match res {
                        Ok(v) => {
                            if create {
                                if let Err(e) = v.save(&self.paths.vault_file()) {
                                    self.notify(format!("cannot save vault: {e}"), true);
                                }
                            }
                            self.vault = Some(v);
                            self.remember_passphrase(&input);
                            self.finish_pending(pending);
                        }
                        Err(e) => {
                            self.notify(e.to_string(), true);
                            self.modal = Modal::Passphrase {
                                create,
                                input: String::new(),
                                pending,
                            };
                        }
                    }
                }
                _ => {
                    self.modal = Modal::Passphrase {
                        create,
                        input,
                        pending,
                    }
                }
            },
            Modal::Confirm { text, action } => match k.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => self.run_confirmed(action),
                KeyCode::Esc | KeyCode::Char('n') => {}
                _ => self.modal = Modal::Confirm { text, action },
            },
            Modal::HostKey {
                host,
                port,
                algo,
                fingerprint,
                stored,
            } => {
                let accept = matches!(
                    (&stored, k.code),
                    (None, KeyCode::Char('y')) | (Some(_), KeyCode::Char('R'))
                );
                if accept {
                    match self.known.trust(&host, port, &algo, &fingerprint) {
                        Ok(()) => {
                            if let Some(id) = self.pending_host_retry.take() {
                                self.start_connect(&id);
                            }
                        }
                        Err(e) => self.notify(e.to_string(), true),
                    }
                } else if matches!(k.code, KeyCode::Esc | KeyCode::Char('n')) {
                    self.pending_host_retry = None;
                    self.notify("connection cancelled: host key not trusted", true);
                } else {
                    self.modal = Modal::HostKey {
                        host,
                        port,
                        algo,
                        fingerprint,
                        stored,
                    };
                }
            }
            Modal::Replay => {
                if matches!(k.code, KeyCode::Esc | KeyCode::Char('q')) {
                    self.replay = None;
                } else {
                    self.modal = Modal::Replay;
                }
            }
            Modal::Prompt {
                title,
                mut input,
                kind,
            } => match k.code {
                KeyCode::Esc => {}
                KeyCode::Backspace => {
                    input.pop();
                    self.modal = Modal::Prompt { title, input, kind };
                }
                KeyCode::Char(c) => {
                    input.push(c);
                    self.modal = Modal::Prompt { title, input, kind };
                }
                KeyCode::Enter => match kind {
                    PromptKind::Tool(t) => self.tool_run(t, input),
                    kind => self.run_prompt(kind, input),
                },
                _ => self.modal = Modal::Prompt { title, input, kind },
            },
            Modal::Palette { mut input, mut sel } => {
                let items = crate::settings::palette_items(self, &input);
                match k.code {
                    KeyCode::Esc => {}
                    KeyCode::Down => {
                        sel = (sel + 1).min(items.len().saturating_sub(1));
                        self.modal = Modal::Palette { input, sel };
                    }
                    KeyCode::Up => {
                        sel = sel.saturating_sub(1);
                        self.modal = Modal::Palette { input, sel };
                    }
                    KeyCode::Backspace => {
                        input.pop();
                        self.modal = Modal::Palette { input, sel: 0 };
                    }
                    KeyCode::Char(c) => {
                        input.push(c);
                        self.modal = Modal::Palette { input, sel: 0 };
                    }
                    KeyCode::Enter => {
                        if let Some((_, a)) = items.get(sel).cloned() {
                            self.run_palette(a);
                        }
                    }
                    _ => self.modal = Modal::Palette { input, sel },
                }
            }
            Modal::Choose {
                title,
                items,
                mut sel,
            } => match k.code {
                KeyCode::Esc => {}
                KeyCode::Down | KeyCode::Char('j') => {
                    sel = (sel + 1).min(items.len() - 1);
                    self.modal = Modal::Choose { title, items, sel };
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    sel = sel.saturating_sub(1);
                    self.modal = Modal::Choose { title, items, sel };
                }
                KeyCode::Enter => {
                    let n = items.len();
                    self.choose_workspace(sel, n);
                }
                _ => self.modal = Modal::Choose { title, items, sel },
            },
            Modal::PluginPerms {
                id,
                mut perms,
                mut sel,
            } => match k.code {
                KeyCode::Esc => {}
                KeyCode::Down | KeyCode::Char('j') => {
                    sel = (sel + 1).min(perms.len().saturating_sub(1));
                    self.modal = Modal::PluginPerms { id, perms, sel };
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    sel = sel.saturating_sub(1);
                    self.modal = Modal::PluginPerms { id, perms, sel };
                }
                KeyCode::Char(' ') => {
                    if let Some(p) = perms.get_mut(sel) {
                        p.1 = !p.1;
                    }
                    self.modal = Modal::PluginPerms { id, perms, sel };
                }
                KeyCode::Enter => {
                    self.enable_plugin(&id, perms.iter().filter(|p| p.1).map(|p| p.0).collect());
                    // Explain how to use it right away.
                    if self
                        .plugin_cache
                        .iter()
                        .any(|p| p.manifest.id == id && p.enabled)
                    {
                        self.show_usage(&id);
                    }
                }
                _ => self.modal = Modal::PluginPerms { id, perms, sel },
            },
            Modal::Devices {
                devices,
                sel,
                scanning,
            } => self.devices_key(k, devices, sel, scanning),
            Modal::AuthChoice { draft, sel } => self.auth_choice_key(k, draft, sel),
            Modal::KeyPicker {
                draft,
                dir,
                keys,
                sel,
            } => self.key_picker_key(k, draft, dir, keys, sel),
            Modal::Secret {
                title,
                input,
                draft,
                kind,
            } => self.secret_key(k, title, input, draft, kind),
            Modal::InstallPreview { offer, preview } => {
                let unverified = self
                    .offers
                    .get(offer)
                    .is_some_and(|o| o.trust != tersh_core::repo::Trust::Official);
                let ok = if unverified {
                    matches!(k.code, KeyCode::Char('Y'))
                } else {
                    matches!(k.code, KeyCode::Char('y') | KeyCode::Char('Y'))
                };
                if ok {
                    self.catalog_install(offer);
                } else if !matches!(k.code, KeyCode::Esc | KeyCode::Char('n')) {
                    self.modal = Modal::InstallPreview { offer, preview };
                }
            }
        }
    }

    fn submit_form(&mut self, f: Form) {
        self.start_auth_wizard(f);
    }

    fn run_confirmed(&mut self, action: ConfirmAction) {
        match action {
            ConfirmAction::DeleteServer(id) => {
                self.disconnect(&id);
                if let Some(s) = self.inventory.get(&id).cloned() {
                    if let Some(v) = self.vault.as_mut() {
                        let ids: Vec<String> = match &s.auth {
                            Auth::Password { secret } => vec![secret.clone()],
                            Auth::Key {
                                passphrase_secret: Some(p),
                                ..
                            }
                            | Auth::Certificate {
                                passphrase_secret: Some(p),
                                ..
                            } => vec![p.clone()],
                            _ => vec![],
                        };
                        for i in ids {
                            v.remove(&i);
                        }
                        if let Err(e) = v.save(&self.paths.vault_file()) {
                            self.notify(format!("vault: {e}"), true);
                        }
                    }
                }
                self.inventory.remove(&id);
                self.save_inventory();
                self.clamp_sel();
            }
            ConfirmAction::DeleteRemote(id, path, is_dir) => self.sftp_delete(&id, path, is_dir),
            ConfirmAction::Admin(id, planned) => self.admin_run_planned(&id, planned),
            ConfirmAction::FreeCommand(id, cmd) => self.admin_run_free(&id, cmd),
            ConfirmAction::AgentInstall(id) => self.agent_install(&id),
            ConfirmAction::AgentCommand(id, cmd) => self.agent_run(&id, cmd),
            ConfirmAction::UninstallPlugin(id) => self.uninstall_plugin(&id),
            ConfirmAction::EnableBundled => self.enable_all_bundled(),
            ConfirmAction::PluginWrite => self.run_plugin_write(),
            ConfirmAction::Tool => self.run_pending_tool(),
            ConfirmAction::RemoveRepo(i) => {
                if self.config.repositories.get(i).is_some_and(|r| !r.official) {
                    self.config.repositories.remove(i);
                    self.save_config();
                }
            }
        }
    }

    fn run_prompt(&mut self, kind: PromptKind, input: String) {
        let input = input.trim().to_string();
        if input.is_empty() {
            return;
        }
        match kind {
            // Handled where the input is validated.
            PromptKind::Tool(t) => self.tool_run(t, input),
            PromptKind::Mkdir
            | PromptKind::Upload
            | PromptKind::Rename(_)
            | PromptKind::Copy(_)
            | PromptKind::Move(_)
            | PromptKind::Chmod(_)
            | PromptKind::FindFiles
            | PromptKind::CompareLocal => self.files_prompt(kind, input),
            PromptKind::NewWorkspace => {
                if self.inventory.workspaces.iter().any(|w| w.name == input) {
                    self.notify("workspace already exists", true);
                    return;
                }
                self.inventory.workspaces.push(Workspace {
                    name: input.clone(),
                    servers: self.selected().map(|s| vec![s.id]).unwrap_or_default(),
                    screen: Some(self.screen.slug().into()),
                });
                self.config.active_workspace = Some(input);
                self.save_inventory();
                self.save_config();
                self.sel = 0;
            }
            PromptKind::AddRepo => {
                if !tersh_core::repo::url_allowed(&input) {
                    self.notify("repository URLs must use https", true);
                    return;
                }
                if self.config.repositories.iter().any(|r| r.url == input) {
                    self.notify("repository already configured", true);
                    return;
                }
                self.config
                    .repositories
                    .push(tersh_core::config::RepoSource {
                        name: input.clone(),
                        url: input,
                        official: false,
                    });
                self.save_config();
                self.notify("repository added (UNVERIFIED source)", false);
            }
            PromptKind::ImportTheme => {
                match tersh_net::import_theme(Path::new(&input), &self.paths.themes_dir(), VERSION)
                {
                    Ok(n) => {
                        self.reload_themes();
                        self.notify(format!("theme '{n}' imported"), false);
                    }
                    Err(e) => self.notify(e.to_string(), true),
                }
            }
            PromptKind::ExportTheme => match tersh_net::export_theme(
                &self.config.theme,
                &self.paths.themes_dir(),
                Path::new(&input),
            ) {
                Ok(()) => self.notify(format!("theme exported to {input}"), false),
                Err(e) => self.notify(e.to_string(), true),
            },
            PromptKind::InstallPluginArchive => match std::fs::read(&input) {
                Ok(bytes) => match tersh_plugin::install::install_archive(&self.plugins, &bytes) {
                    Ok(m) => self.notify(
                        format!("plugin '{}' installed, enable it with Enter", m.id),
                        false,
                    ),
                    Err(e) => self.notify(e.to_string(), true),
                },
                Err(e) => self.notify(format!("{input}: {e}"), true),
            },
            PromptKind::PluginAsk(_) => self.ask_answer = Some(input),
            PromptKind::ScanSubnet => self.start_discovery(Some(input)),
            PromptKind::MakerHex => self.maker_set_hex(&input),
            PromptKind::MakerSave => self.maker_save(&input),
            PromptKind::KeyFolder(_) | PromptKind::KeyManual(_) => self.key_prompt(kind, input),
            PromptKind::AgentDir => {
                self.config.agent_dir = Some(input);
                self.save_config();
            }
            PromptKind::Rebind(action) => {
                if action.contains('/') {
                    if input.is_empty() {
                        self.config.plugin_keys.remove(&action);
                    } else if let Err(e) = KeySpec::parse(&input) {
                        return self.notify(e.to_string(), true);
                    } else {
                        self.config.plugin_keys.insert(action.clone(), input);
                    }
                    self.save_config();
                    return self.notify(format!("'{action}' rebound"), false);
                }
                let mut ov = self.config.keybindings.clone();
                ov.insert(action.clone(), input);
                match keybindings::resolve(&ov) {
                    Ok(k) => {
                        self.keys = k;
                        self.config.keybindings = ov;
                        self.save_config();
                        self.notify(format!("'{action}' rebound"), false);
                    }
                    Err(e) => self.notify(e.to_string(), true),
                }
            }
            PromptKind::AdminFilter => {
                self.admin.filter = input;
                self.admin.sel = 0;
            }
        }
    }

    pub fn run_palette(&mut self, a: PalAction) {
        match a {
            PalAction::Goto(s) => self.goto(s),
            PalAction::Connect(id) => self.start_connect(&id),
            PalAction::AddServer => {
                self.goto(Screen::Servers);
                self.open_add_form();
            }
            PalAction::Import => {
                self.goto(Screen::Servers);
                self.import_ssh_config();
            }
            PalAction::Help => self.modal = Modal::Help,
            PalAction::Quit => self.quit = true,
            PalAction::Disconnect(id) => self.disconnect(&id),
            PalAction::UnlockVault => {
                if self.vault.is_some() || self.try_auto_unlock() {
                    self.notify("the vault is unlocked", false);
                } else {
                    let create = !Vault::exists(&self.paths.vault_file());
                    self.modal = Modal::Passphrase {
                        create,
                        input: String::new(),
                        pending: Pending::Unlock,
                    };
                }
            }
            PalAction::Doc(i) => {
                if let Some((title, text)) = crate::docs::TOPICS.get(i) {
                    self.modal = Modal::Text {
                        title: title.to_string(),
                        lines: crate::docs::wrap(text, 96),
                        scroll: 0,
                    };
                }
            }
            PalAction::Discover => self.start_discovery(None),
            PalAction::ThemeMaker => self.maker_open(None),
            PalAction::History => self.show_history(),
            PalAction::Workspaces => self.open_workspaces(),
            PalAction::PluginCommand(p, n) => {
                let server = self
                    .active_conn()
                    .map(|c| (c.server.id.clone(), c.server.name.clone()));
                let data = serde_json::json!({
                    "name": n,
                    "server_id": server.as_ref().map(|s| s.0.clone()),
                    "server_name": server.as_ref().map(|s| s.1.clone()),
                });
                self.send_plugin_event(&p, "command", data);
            }
            PalAction::SftpAction(p, n) => self.run_sftp_action(&p, &n),
            PalAction::PluginAction(p, n) => self.run_action(&p, &n),
            PalAction::Tool(t) => self.tool(t),
            PalAction::AdminTab(i) => {
                self.admin.tab = i;
                self.goto(Screen::Admin);
            }
        }
    }
}

fn util_time(at: u64) -> String {
    crate::util_more::fmt_time(at)
}

/// Copies text with the OSC 52 sequence, which most modern terminals honor
/// (including over SSH).
pub fn copy_to_clipboard(text: &str) {
    use std::io::Write;
    let mut out = std::io::stdout();
    let _ = write!(
        out,
        "\x1b]52;c;{}\x07",
        crate::util_more::base64(text.as_bytes())
    );
    let _ = out.flush();
}

const WELCOME: &str = "Welcome to Tersh.\n\n  a  add a server        i  import ~/.ssh/config\n  Enter  connect         /  search servers\n  Ctrl+P command palette F1-F9 switch screens\n  ?  help for the current screen\n\nHost keys are always verified: unknown or changed keys need your explicit confirmation.\nPasswords live in an encrypted vault, never in the configuration files.\nEverything is configurable from the Settings screen (F8).\n\nPress any key to continue.";
