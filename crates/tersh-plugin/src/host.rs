use crate::{io, Error, Installed, Result};
use std::process::Stdio;
use std::time::Duration;
use tersh_core::plugin::{
    authorize, Grants, HostMessage, HostReply, Permission, PluginMsg, PluginRequest,
};
use tersh_core::{version, PLUGIN_API_VERSION};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

const MAX_LINE: usize = 1024 * 1024;
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
/// Dialogs wait for the user; HTTP calls may be slow (AI providers).
const DIALOG_TIMEOUT: Duration = Duration::from_secs(900);
const HTTP_TIMEOUT: Duration = Duration::from_secs(330);
const MAX_INVALID: u32 = 20;

/// A permitted request forwarded to the application; answer through `reply`.
pub struct PluginCall {
    pub plugin_id: String,
    pub req: PluginRequest,
    pub reply: oneshot::Sender<HostMessage>,
}

pub struct PluginHandle {
    pub id: String,
    grants: Grants,
    out: mpsc::UnboundedSender<HostReply>,
    task: JoinHandle<()>,
}

impl PluginHandle {
    /// Starts the plugin process and completes the handshake.
    pub async fn spawn(p: &Installed, calls: mpsc::UnboundedSender<PluginCall>) -> Result<Self> {
        if let Some(problem) = &p.problem {
            return Err(Error::Invalid(problem.clone()));
        }
        let id = p.manifest.id.clone();
        let dir = p.dir.canonicalize().map_err(io)?;
        // Built-in plugins run inside the Tersh executable (`tersh --plugin <id>`).
        let (program, args): (std::path::PathBuf, Vec<String>) = if p.manifest.entry == "@self" {
            (
                std::env::current_exe().map_err(io)?,
                p.manifest.args.clone(),
            )
        } else {
            let entry = crate::install::resolve_entry(&dir, &p.manifest.entry)
                .and_then(|e| e.canonicalize().ok())
                .ok_or_else(|| Error::Runtime(id.clone(), "entry point not found".into()))?;
            // Symlinks must not let the entry point leave the plugin folder.
            if !entry.starts_with(&dir) {
                return Err(Error::Runtime(
                    id,
                    "entry point escapes the plugin directory".into(),
                ));
            }
            (entry, Vec::new())
        };

        let mut cmd = Command::new(&program);
        cmd.args(&args);
        cmd.current_dir(&dir)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if let Some(path) = std::env::var_os("PATH") {
            cmd.env("PATH", path);
        }
        cmd.env("TERSH_PLUGIN_API", PLUGIN_API_VERSION)
            .env("TERSH_PLUGIN_ID", &id);
        let mut child = cmd
            .spawn()
            .map_err(|e| Error::Runtime(id.clone(), e.to_string()))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| Error::Runtime(id.clone(), "no stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::Runtime(id.clone(), "no stdout".into()))?;

        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<HostReply>();
        let writer_id = id.clone();
        tokio::spawn(async move {
            let mut stdin = stdin;
            while let Some(r) = out_rx.recv().await {
                let Ok(mut line) = serde_json::to_string(&r) else {
                    continue;
                };
                line.push('\n');
                if stdin.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
                if stdin.flush().await.is_err() {
                    break;
                }
            }
            let _ = writer_id;
        });

        let grants = p.grants.clone();
        let (ready_tx, ready_rx) = oneshot::channel::<std::result::Result<(), String>>();
        let task = tokio::spawn(read_loop(
            id.clone(),
            p.manifest.permissions.clone().into_iter().collect(),
            grants.clone(),
            stdout,
            out_tx.clone(),
            calls,
            ready_tx,
            child,
        ));
        match tokio::time::timeout(HELLO_TIMEOUT, ready_rx).await {
            Ok(Ok(Ok(()))) => Ok(Self {
                id,
                grants,
                out: out_tx,
                task,
            }),
            Ok(Ok(Err(e))) => {
                task.abort();
                Err(Error::Runtime(id, e))
            }
            _ => {
                task.abort();
                Err(Error::Runtime(id, "no valid hello received in time".into()))
            }
        }
    }

    /// Sends an application event to the plugin if it holds `Events`.
    pub fn send_event(&self, name: &str, data: serde_json::Value) {
        if self.grants.allows(Permission::Events) {
            let _ = self.out.send(HostReply {
                id: 0,
                msg: HostMessage::Event {
                    name: name.into(),
                    data,
                },
            });
        }
    }

    /// Delivers an event regardless of `Events` (command invocations, inter-plugin calls).
    pub fn send_direct(&self, name: &str, data: serde_json::Value) {
        let _ = self.out.send(HostReply {
            id: 0,
            msg: HostMessage::Event {
                name: name.into(),
                data,
            },
        });
    }

    pub fn is_running(&self) -> bool {
        !self.task.is_finished()
    }
    pub fn stop(&self) {
        self.task.abort();
    }
}

impl Drop for PluginHandle {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn read_line_limited<R: tokio::io::AsyncBufRead + Unpin>(
    r: &mut R,
    buf: &mut Vec<u8>,
) -> std::io::Result<bool> {
    buf.clear();
    loop {
        let chunk = r.fill_buf().await?;
        if chunk.is_empty() {
            return Ok(!buf.is_empty());
        }
        if let Some(i) = chunk.iter().position(|b| *b == b'\n') {
            buf.extend_from_slice(&chunk[..i]);
            r.consume(i + 1);
            return Ok(true);
        }
        let n = chunk.len();
        buf.extend_from_slice(chunk);
        r.consume(n);
        if buf.len() > MAX_LINE {
            return Err(std::io::Error::other("message too large"));
        }
    }
}

const RATE_PER_SEC: f64 = 100.0;
const BURST: f64 = 200.0;

/// Token bucket limiting the requests of one plugin.
struct Budget {
    tokens: f64,
    at: std::time::Instant,
}

impl Budget {
    fn new() -> Self {
        Self {
            tokens: BURST,
            at: std::time::Instant::now(),
        }
    }

    /// Takes one token; returns how long to wait when none is left.
    fn take(&mut self) -> Option<std::time::Duration> {
        let now = std::time::Instant::now();
        let gained = now.duration_since(self.at).as_secs_f64() * RATE_PER_SEC;
        self.tokens = (self.tokens + gained).min(BURST);
        self.at = now;
        self.tokens -= 1.0;
        (self.tokens < 0.0).then(|| std::time::Duration::from_secs_f64(-self.tokens / RATE_PER_SEC))
    }
}

#[allow(clippy::too_many_arguments)]
async fn read_loop(
    id: String,
    _requested: Vec<Permission>,
    grants: Grants,
    stdout: tokio::process::ChildStdout,
    out: mpsc::UnboundedSender<HostReply>,
    calls: mpsc::UnboundedSender<PluginCall>,
    ready: oneshot::Sender<std::result::Result<(), String>>,
    mut child: tokio::process::Child,
) {
    let mut rd = BufReader::new(stdout);
    let mut buf = Vec::new();
    let mut ready = Some(ready);
    let mut invalid = 0u32;
    let mut greeted = false;
    let mut budget = Budget::new();
    loop {
        match read_line_limited(&mut rd, &mut buf).await {
            Ok(true) => {}
            _ => break,
        }
        let text = String::from_utf8_lossy(&buf).into_owned();
        if text.trim().is_empty() {
            continue;
        }
        // A plugin that floods is slowed down: its pipe fills and it waits.
        if let Some(wait) = budget.take() {
            tokio::time::sleep(wait).await;
        }
        let msg: PluginMsg = match serde_json::from_str(&text) {
            Ok(m) => m,
            Err(e) => {
                invalid += 1;
                let _ = out.send(HostReply {
                    id: 0,
                    msg: HostMessage::Error {
                        message: format!("invalid message: {e}"),
                    },
                });
                if invalid > MAX_INVALID {
                    break;
                }
                continue;
            }
        };
        if !greeted {
            let verdict = match &msg.req {
                PluginRequest::Hello { plugin, api } if plugin == &id => {
                    version::satisfies(PLUGIN_API_VERSION, api)
                        .map_err(|e| e.to_string())
                        .and_then(|ok| {
                            if ok {
                                Ok(())
                            } else {
                                Err(format!(
                                    "plugin needs API {api}, host provides {PLUGIN_API_VERSION}"
                                ))
                            }
                        })
                }
                PluginRequest::Hello { .. } => Err("hello carries another plugin id".into()),
                _ => Err("first message must be hello".into()),
            };
            match verdict {
                Ok(()) => {
                    greeted = true;
                    let _ = out.send(HostReply {
                        id: msg.id,
                        msg: HostMessage::Ok {
                            data: serde_json::json!({ "api": PLUGIN_API_VERSION }),
                        },
                    });
                    if let Some(r) = ready.take() {
                        let _ = r.send(Ok(()));
                    }
                }
                Err(e) => {
                    if let Some(r) = ready.take() {
                        let _ = r.send(Err(e));
                    }
                    break;
                }
            }
            continue;
        }
        if matches!(msg.req, PluginRequest::Hello { .. }) {
            let _ = out.send(HostReply {
                id: msg.id,
                msg: HostMessage::Error {
                    message: "already greeted".into(),
                },
            });
            continue;
        }
        if let Err(e) = authorize(&grants, &msg.req) {
            let _ = out.send(HostReply {
                id: msg.id,
                msg: HostMessage::Error {
                    message: e.to_string(),
                },
            });
            continue;
        }
        let limit = match &msg.req {
            PluginRequest::AskUser { .. } | PluginRequest::ShowText { .. } => DIALOG_TIMEOUT,
            PluginRequest::HttpRequest { .. } => HTTP_TIMEOUT,
            _ => CALL_TIMEOUT,
        };
        let (tx, rx) = oneshot::channel();
        if calls
            .send(PluginCall {
                plugin_id: id.clone(),
                req: msg.req,
                reply: tx,
            })
            .is_err()
        {
            break;
        }
        let (out2, rid) = (out.clone(), msg.id);
        tokio::spawn(async move {
            let reply = match tokio::time::timeout(limit, rx).await {
                Ok(Ok(m)) => m,
                _ => HostMessage::Error {
                    message: "the application did not answer in time".into(),
                },
            };
            let _ = out2.send(HostReply {
                id: rid,
                msg: reply,
            });
        });
    }
    if let Some(r) = ready.take() {
        let _ = r.send(Err("plugin exited before hello".into()));
    }
    let _ = child.kill().await;
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use tersh_core::plugin::Manifest;

    fn plugin(dir: &std::path::Path, script: &str, perms: &[Permission]) -> Installed {
        let d = dir.join("t");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("run.sh"), script).unwrap();
        std::fs::set_permissions(d.join("run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let manifest = Manifest::from_toml("id='t'\nname='T'\nversion='1.0.0'\napi='>=1.0.0,<2.0.0'\nentry='run.sh'\npermissions=['ui','metrics','ssh_exec']\n").unwrap();
        Installed {
            manifest,
            dir: d,
            enabled: true,
            grants: Grants(perms.iter().copied().collect()),
            problem: None,
        }
    }

    const HELLO: &str = "#!/bin/sh\necho '{\"id\":1,\"type\":\"hello\",\"plugin\":\"t\",\"api\":\">=1.0.0,<2.0.0\"}'\nread line\n";

    #[tokio::test]
    async fn handshake_permissions_and_forwarding() {
        let t = tempfile::tempdir().unwrap();
        // After hello: allowed notify, denied exec, then waits so the process stays alive.
        let script = format!("{HELLO}echo '{{\"id\":2,\"type\":\"notify\",\"text\":\"hi\"}}'\necho '{{\"id\":3,\"type\":\"exec\",\"server_id\":\"s\",\"command\":\"id\"}}'\nsleep 3\n");
        let p = plugin(t.path(), &script, &[Permission::Ui]);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let h = PluginHandle::spawn(&p, tx).await.unwrap();
        let call = tokio::time::timeout(Duration::from_secs(3), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(call.plugin_id, "t");
        assert_eq!(call.req, PluginRequest::Notify { text: "hi".into() });
        call.reply
            .send(HostMessage::Ok {
                data: serde_json::json!(true),
            })
            .unwrap();
        // The exec request was denied inside the host and never reaches the application.
        assert!(tokio::time::timeout(Duration::from_millis(500), rx.recv())
            .await
            .is_err());
        assert!(h.is_running());
    }

    #[tokio::test]
    async fn wrong_hello_is_rejected() {
        let t = tempfile::tempdir().unwrap();
        let p = plugin(t.path(), "#!/bin/sh\necho '{\"id\":1,\"type\":\"hello\",\"plugin\":\"other\",\"api\":\">=1.0.0\"}'\nsleep 2\n", &[]);
        let (tx, _rx) = mpsc::unbounded_channel();
        assert!(PluginHandle::spawn(&p, tx).await.is_err());
    }

    #[tokio::test]
    async fn incompatible_api_and_silent_plugins_are_rejected() {
        let t = tempfile::tempdir().unwrap();
        let p = plugin(t.path(), "#!/bin/sh\necho '{\"id\":1,\"type\":\"hello\",\"plugin\":\"t\",\"api\":\">=2.0.0\"}'\nsleep 2\n", &[]);
        let (tx, _rx) = mpsc::unbounded_channel();
        assert!(PluginHandle::spawn(&p, tx).await.is_err());
        let t2 = tempfile::tempdir().unwrap();
        let p2 = plugin(t2.path(), "#!/bin/sh\nsleep 10\n", &[]);
        let (tx2, _rx2) = mpsc::unbounded_channel();
        assert!(PluginHandle::spawn(&p2, tx2).await.is_err());
    }

    #[tokio::test]
    async fn events_respect_the_events_permission() {
        let t = tempfile::tempdir().unwrap();
        let script = format!("{HELLO}read ev\necho \"{{\\\"id\\\":9,\\\"type\\\":\\\"notify\\\",\\\"text\\\":\\\"got\\\"}}\"\nsleep 3\n");
        // `read line` in HELLO consumes the hello reply; the next line must be our event.
        let p = plugin(t.path(), &script, &[Permission::Ui, Permission::Events]);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let h = PluginHandle::spawn(&p, tx).await.unwrap();
        h.send_event("server_connected", serde_json::json!({"name":"x"}));
        let call = tokio::time::timeout(Duration::from_secs(3), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(call.req, PluginRequest::Notify { text: "got".into() });
    }

    #[tokio::test]
    async fn entry_symlink_cannot_escape() {
        let t = tempfile::tempdir().unwrap();
        let p = plugin(t.path(), "#!/bin/sh\n", &[]);
        std::fs::remove_file(p.dir.join("run.sh")).unwrap();
        std::os::unix::fs::symlink("/bin/sh", p.dir.join("run.sh")).unwrap();
        let (tx, _rx) = mpsc::unbounded_channel();
        assert!(PluginHandle::spawn(&p, tx).await.is_err());
    }
}
