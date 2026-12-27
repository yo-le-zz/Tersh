//! Plugin manifests, permissions and the runtime protocol description.
//!
//! Runtime model: a plugin is an external executable started by Tersh and
//! talking JSON lines over stdin/stdout. It runs in its own process and every
//! host call is checked against the permissions the user granted.

use crate::{version, Error, Result, PLUGIN_API_VERSION};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// Add commands, views and panels to the UI.
    Ui,
    /// Read monitoring metrics.
    Metrics,
    /// List servers (never secrets).
    ServersRead,
    /// Run commands on connected servers.
    SshExec,
    /// Read or write remote files through SFTP.
    Sftp,
    /// Receive application events.
    Events,
    /// Expose or call functions of other plugins.
    InterPlugin,
    /// Add, change and remove servers (never secrets).
    ServersWrite,
    /// Connect to and disconnect from servers.
    Connections,
    /// Read and change application settings.
    Config,
    /// Read, preview and save themes.
    Themes,
    /// A private encrypted store for the plugin (derived key per plugin).
    Vault,
    /// HTTP requests made by Tersh on behalf of the plugin.
    Network,
}

impl Permission {
    /// Sensitive permissions are highlighted in the confirmation dialog.
    pub fn is_sensitive(self) -> bool {
        matches!(
            self,
            Permission::SshExec
                | Permission::Sftp
                | Permission::ServersWrite
                | Permission::Connections
                | Permission::Network
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    /// Plugin API range this plugin was written for, e.g. "^1" style is NOT
    /// supported; use ">=1.0.0,<2.0.0".
    pub api: String,
    /// Executable relative to the plugin directory.
    pub entry: String,
    /// Arguments for the entry point (only used with the built-in `@self` entry).
    #[serde(default)]
    pub args: Vec<String>,
    /// Human readable explanation of how to use the plugin (shown in the Plugins screen).
    #[serde(default)]
    pub usage: String,
    #[serde(default)]
    pub permissions: BTreeSet<Permission>,
    /// Other plugin ids, with a version requirement.
    #[serde(default)]
    pub dependencies: Vec<Dependency>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dependency {
    pub id: String,
    pub version: String,
}

impl Manifest {
    pub fn from_toml(s: &str) -> Result<Self> {
        let m: Manifest =
            toml::from_str(s).map_err(|e| Error::Invalid(format!("plugin manifest: {e}")))?;
        m.validate()?;
        Ok(m)
    }

    pub fn validate(&self) -> Result<()> {
        let id_ok = !self.id.is_empty()
            && self.id.len() <= 64
            && self
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
        if !id_ok {
            return Err(Error::Invalid(
                "plugin id must be lowercase letters, digits, '-' or '_'".into(),
            ));
        }
        version::Version::parse(&self.version)?;
        // Built-in plugins run inside the Tersh executable itself: `tersh --plugin <id>`.
        if self.entry == "@self" {
            return if self.args == ["--plugin", self.id.as_str()] {
                Ok(())
            } else {
                Err(Error::Invalid(
                    "entry '@self' requires args = [\"--plugin\", \"<id>\"]".into(),
                ))
            };
        }
        // The entry point must stay inside the plugin directory.
        let e = std::path::Path::new(&self.entry);
        let escapes = e.is_absolute()
            || e.components().any(|c| {
                matches!(
                    c,
                    std::path::Component::ParentDir | std::path::Component::Prefix(_)
                )
            });
        if self.entry.is_empty() || escapes {
            return Err(Error::Invalid(
                "plugin entry must be a relative path inside the plugin directory".into(),
            ));
        }
        Ok(())
    }

    pub fn check_api(&self) -> Result<()> {
        if version::satisfies(PLUGIN_API_VERSION, &self.api)? {
            Ok(())
        } else {
            Err(Error::Incompatible(format!(
                "plugin '{}' needs plugin API {} but this Tersh provides {}",
                self.id, self.api, PLUGIN_API_VERSION
            )))
        }
    }

    /// Checks that all dependencies are present with a matching version.
    pub fn check_dependencies(&self, installed: &[(String, String)]) -> Result<()> {
        for d in &self.dependencies {
            let found = installed.iter().find(|(id, _)| id == &d.id);
            match found {
                None => {
                    return Err(Error::Incompatible(format!(
                        "missing dependency '{}'",
                        d.id
                    )))
                }
                Some((_, v)) if !version::satisfies(v, &d.version)? => {
                    return Err(Error::Incompatible(format!(
                        "dependency '{}' {} does not satisfy {}",
                        d.id, v, d.version
                    )))
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// Permissions granted by the user; a plugin gets only the intersection of
/// what it asked and what was granted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grants(pub BTreeSet<Permission>);

impl Grants {
    pub fn allows(&self, p: Permission) -> bool {
        self.0.contains(&p)
    }
    pub fn require(&self, p: Permission) -> Result<()> {
        if self.allows(p) {
            Ok(())
        } else {
            Err(Error::Invalid(format!("permission denied: {p:?}")))
        }
    }
}

/// Plugin -> host message. One JSON object per line:
/// `{"id":1,"type":"list_servers"}`. The host answers with the same `id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginMsg {
    pub id: u64,
    #[serde(flatten)]
    pub req: PluginRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PluginRequest {
    /// First message sent by the plugin.
    Hello {
        plugin: String,
        api: String,
    },
    AddCommand {
        name: String,
        title: String,
    },
    AddView {
        view: String,
        title: String,
        text: String,
        #[serde(default)]
        series: Vec<f64>,
    },
    AddPanel {
        panel: String,
        title: String,
        text: String,
        /// Screen showing the panel (default: dashboard).
        #[serde(default)]
        screen: Option<String>,
    },
    /// An action offered in the menus of the given places, optionally with a key.
    AddAction {
        name: String,
        title: String,
        places: Vec<String>,
        #[serde(default)]
        key: Option<String>,
    },
    /// Text in the status bar; null removes it.
    SetStatus {
        #[serde(default)]
        text: Option<String>,
    },
    /// Replaces a text of the interface; an empty text restores it.
    UiOverride {
        slot: String,
        text: String,
    },
    SetKeybinding {
        action: String,
        key: String,
    },
    AddSftpAction {
        name: String,
        title: String,
    },
    /// A command proposed in the guided shell list; the user still confirms each run.
    AddAdminTool {
        name: String,
        title: String,
        command: String,
    },
    SetTheme {
        name: String,
    },
    ListServers,
    /// Names of the available themes and the current one.
    ListThemes,
    /// Opens a text dialog in the UI.
    /// Opens a text dialog; the reply is sent when the user closes it.
    ShowText {
        title: String,
        text: String,
    },
    /// Asks the user for a line of text; the reply holds `text` (null when cancelled).
    AskUser {
        title: String,
        #[serde(default)]
        default: String,
        #[serde(default)]
        secret: bool,
    },
    GetTheme {
        #[serde(default)]
        name: Option<String>,
    },
    /// Temporarily applies colors (live preview); `colors: null` reverts.
    PreviewTheme {
        #[serde(default)]
        colors: Option<serde_json::Value>,
    },
    SaveTheme {
        name: String,
        colors: serde_json::Value,
    },
    GetConfig,
    SetConfig {
        key: String,
        value: serde_json::Value,
    },
    AddServer {
        name: String,
        host: String,
        user: String,
        #[serde(default)]
        port: Option<u16>,
        #[serde(default)]
        group: Option<String>,
        #[serde(default)]
        key_path: Option<String>,
    },
    UpdateServer {
        server_id: String,
        #[serde(default)]
        changes: serde_json::Value,
    },
    RemoveServer {
        server_id: String,
    },
    Connect {
        server_id: String,
    },
    Disconnect {
        server_id: String,
    },
    Goto {
        screen: String,
    },
    ActiveServer,
    SftpRead {
        server_id: String,
        path: String,
        #[serde(default)]
        max_bytes: Option<u64>,
    },
    SftpWrite {
        server_id: String,
        path: String,
        text: String,
    },
    VaultGet {
        key: String,
    },
    VaultSet {
        key: String,
        value: String,
    },
    VaultDelete {
        key: String,
    },
    VaultList,
    HttpRequest {
        method: String,
        url: String,
        #[serde(default)]
        headers: std::collections::BTreeMap<String, String>,
        #[serde(default)]
        body: Option<String>,
        #[serde(default)]
        timeout_secs: Option<u64>,
    },
    GetMetrics {
        server_id: String,
    },
    Notify {
        text: String,
    },
    Exec {
        server_id: String,
        command: String,
    },
    SftpList {
        server_id: String,
        path: String,
    },
    Expose {
        name: String,
    },
    Call {
        plugin: String,
        name: String,
        #[serde(default)]
        args: serde_json::Value,
    },
}

/// Host -> plugin message (reply to a request, or an event with `id` 0).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostReply {
    pub id: u64,
    #[serde(flatten)]
    pub msg: HostMessage,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostMessage {
    Ok {
        data: serde_json::Value,
    },
    Error {
        message: String,
    },
    /// Event delivered to plugins holding `Events`.
    Event {
        name: String,
        data: serde_json::Value,
    },
}

impl PluginRequest {
    /// Permission required to perform this request.
    pub fn required_permission(&self) -> Option<Permission> {
        use PluginRequest::*;
        match self {
            Hello { .. } => None,
            ListThemes | ShowText { .. } | AskUser { .. } | Goto { .. } => Some(Permission::Ui),
            GetTheme { .. } | PreviewTheme { .. } | SaveTheme { .. } => Some(Permission::Themes),
            GetConfig | SetConfig { .. } | SetKeybinding { .. } => Some(Permission::Config),
            AddAction { .. } | SetStatus { .. } | UiOverride { .. } => Some(Permission::Ui),
            AddServer { .. } | UpdateServer { .. } | RemoveServer { .. } => {
                Some(Permission::ServersWrite)
            }
            Connect { .. } | Disconnect { .. } => Some(Permission::Connections),
            ActiveServer => Some(Permission::ServersRead),
            SftpRead { .. } | SftpWrite { .. } => Some(Permission::Sftp),
            VaultGet { .. } | VaultSet { .. } | VaultDelete { .. } | VaultList => {
                Some(Permission::Vault)
            }
            HttpRequest { .. } => Some(Permission::Network),
            AddCommand { .. }
            | AddView { .. }
            | AddPanel { .. }
            | AddSftpAction { .. }
            | AddAdminTool { .. }
            | SetTheme { .. }
            | Notify { .. } => Some(Permission::Ui),
            ListServers => Some(Permission::ServersRead),
            GetMetrics { .. } => Some(Permission::Metrics),
            Exec { .. } => Some(Permission::SshExec),
            SftpList { .. } => Some(Permission::Sftp),
            Expose { .. } | Call { .. } => Some(Permission::InterPlugin),
        }
    }
}

/// Central permission gate used by the host before executing any request.
pub fn authorize(grants: &Grants, req: &PluginRequest) -> Result<()> {
    match req.required_permission() {
        Some(p) => grants.require(p),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: &str = "id='hello'\nname='Hello'\nversion='1.0.0'\napi='>=1.0.0,<2.0.0'\nentry='bin/hello'\npermissions=['ui','metrics']\n";

    #[test]
    fn parses_and_checks() {
        let m = Manifest::from_toml(M).unwrap();
        assert!(m.permissions.contains(&Permission::Metrics));
        m.check_api().unwrap();
    }

    #[test]
    fn rejects_path_escape_and_bad_id() {
        assert!(Manifest::from_toml(&M.replace("bin/hello", "../x")).is_err());
        assert!(Manifest::from_toml(&M.replace("bin/hello", "/bin/sh")).is_err());
        assert!(Manifest::from_toml(&M.replace("id='hello'", "id='Hello World'")).is_err());
    }

    #[test]
    fn api_incompatibility_detected() {
        let m = Manifest::from_toml(&M.replace(">=1.0.0,<2.0.0", ">=2.0.0")).unwrap();
        assert!(m.check_api().is_err());
    }

    #[test]
    fn dependency_checks() {
        let mut m = Manifest::from_toml(M).unwrap();
        m.dependencies.push(Dependency {
            id: "base".into(),
            version: ">=1.2.0".into(),
        });
        assert!(m.check_dependencies(&[]).is_err());
        assert!(m
            .check_dependencies(&[("base".into(), "1.1.0".into())])
            .is_err());
        assert!(m
            .check_dependencies(&[("base".into(), "1.2.3".into())])
            .is_ok());
    }

    #[test]
    fn exec_needs_explicit_grant() {
        let mut g = Grants::default();
        g.0.insert(Permission::Ui);
        let req = PluginRequest::Exec {
            server_id: "s".into(),
            command: "id".into(),
        };
        assert!(authorize(&g, &req).is_err());
        g.0.insert(Permission::SshExec);
        assert!(authorize(&g, &req).is_ok());
        assert!(Permission::SshExec.is_sensitive() && !Permission::Ui.is_sensitive());
    }

    #[test]
    fn wire_format_roundtrip() {
        let m: PluginMsg =
            serde_json::from_str(r#"{"id":7,"type":"get_metrics","server_id":"abc"}"#).unwrap();
        assert_eq!(m.id, 7);
        assert_eq!(
            m.req,
            PluginRequest::GetMetrics {
                server_id: "abc".into()
            }
        );
        let r = HostReply {
            id: 7,
            msg: HostMessage::Error {
                message: "no".into(),
            },
        };
        assert_eq!(
            serde_json::to_string(&r).unwrap(),
            r#"{"id":7,"type":"error","message":"no"}"#
        );
        assert!(serde_json::from_str::<PluginMsg>(r#"{"id":1,"type":"unknown_thing"}"#).is_err());
    }
}
