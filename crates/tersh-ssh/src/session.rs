use crate::SshError;
use russh::client::{self, Handle};
use russh::keys::{self, HashAlg, PrivateKeyWithHashAlg};
use russh::{ChannelMsg, Disconnect};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tersh_core::known_hosts::{HostCheck, KnownHosts};
use tersh_core::model::{Auth, Server};
use tersh_core::vault::Secret;

/// Secrets resolved by the caller (from the vault) for one connection.
#[derive(Default)]
pub struct AuthSecrets {
    pub password: Option<Secret>,
    pub key_passphrase: Option<Secret>,
}

#[derive(Debug, Clone, Default)]
pub struct ExecOutput {
    pub stdout: String,
    pub stderr: String,
    pub code: Option<u32>,
}

const MAX_OUTPUT: usize = 16 * 1024 * 1024;

type Failure = Arc<Mutex<Option<SshError>>>;

struct Client {
    host: String,
    port: u16,
    known: KnownHosts,
    failure: Failure,
}

impl client::Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &keys::PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let (algo, fingerprint) = match key {
            keys::PublicKeyOrCertificate::PublicKey { key, .. } => (
                key.algorithm().to_string(),
                key.fingerprint(HashAlg::Sha256).to_string(),
            ),
            keys::PublicKeyOrCertificate::Certificate(c) => (
                c.algorithm().to_string(),
                c.public_key().fingerprint(HashAlg::Sha256).to_string(),
            ),
        };
        let verdict = match self.known.check(&self.host, self.port, &algo, &fingerprint) {
            HostCheck::Trusted => return Ok(true),
            HostCheck::Unknown => SshError::HostKeyUnknown {
                host: self.host.clone(),
                port: self.port,
                algo,
                fingerprint,
            },
            HostCheck::Changed { stored } => SshError::HostKeyChanged {
                host: self.host.clone(),
                port: self.port,
                algo,
                fingerprint,
                stored,
            },
        };
        if let Ok(mut f) = self.failure.lock() {
            *f = Some(verdict);
        }
        // Never accept silently: the handshake is aborted.
        Ok(false)
    }
}

pub struct Session {
    handle: Handle<Client>,
    /// The jump host this session goes through, kept open as long as it lives.
    _via: Option<Arc<Session>>,
}

impl Session {
    /// Connects and authenticates. Host keys are always verified against
    /// `known`; unknown or changed keys abort with a dedicated error.
    pub async fn connect(
        server: &Server,
        secrets: &AuthSecrets,
        known: &KnownHosts,
    ) -> Result<Self, SshError> {
        Self::connect_via(None, server, secrets, known).await
    }

    /// Like `connect`, reaching the server through `via` (ProxyJump). The host
    /// key of every hop is checked against its own name and port.
    pub async fn connect_via(
        via: Option<Arc<Session>>,
        server: &Server,
        secrets: &AuthSecrets,
        known: &KnownHosts,
    ) -> Result<Self, SshError> {
        let failure: Failure = Arc::new(Mutex::new(None));
        let client = Client {
            host: server.host.clone(),
            port: server.port,
            known: known.clone(),
            failure: failure.clone(),
        };
        let config = Arc::new(client::Config {
            inactivity_timeout: Some(Duration::from_secs(300)),
            keepalive_interval: Some(Duration::from_secs(30)),
            ..Default::default()
        });
        let timeout = server.connect_timeout_secs.max(1);
        let addr = (server.host.as_str(), server.port);
        let dial = async {
            match &via {
                None => client::connect(config, addr, client).await,
                Some(jump) => {
                    let stream = jump.direct(&server.host, server.port).await?;
                    client::connect_stream(config, stream, client).await
                }
            }
        };
        let connected = tokio::time::timeout(Duration::from_secs(timeout), dial).await;
        let mut handle = match connected {
            Err(_) => return Err(SshError::Timeout(timeout)),
            Ok(Err(e)) => {
                if let Some(f) = failure.lock().ok().and_then(|mut f| f.take()) {
                    return Err(f);
                }
                return Err(SshError::Connect(e.to_string()));
            }
            Ok(Ok(h)) => h,
        };

        let ok = authenticate(&mut handle, server, secrets).await?;
        if !ok {
            return Err(SshError::Auth("the server rejected the credentials".into()));
        }
        Ok(Self { handle, _via: via })
    }

    /// A TCP connection made by the server on our behalf.
    pub async fn direct(
        &self,
        host: &str,
        port: u16,
    ) -> Result<russh::ChannelStream<client::Msg>, russh::Error> {
        let ch = self
            .handle
            .channel_open_direct_tcpip(host, u32::from(port), "127.0.0.1", 0)
            .await?;
        Ok(ch.into_stream())
    }

    /// Runs one command, collecting output. A timeout is mandatory so a
    /// hung remote command cannot freeze the UI.
    pub async fn exec(&self, command: &str, timeout_secs: u64) -> Result<ExecOutput, SshError> {
        let run = async {
            let mut ch = self
                .handle
                .channel_open_session()
                .await
                .map_err(|e| SshError::Channel(e.to_string()))?;
            ch.exec(true, command)
                .await
                .map_err(|e| SshError::Channel(e.to_string()))?;
            let mut out = ExecOutput::default();
            let (mut so, mut se) = (Vec::new(), Vec::new());
            while let Some(msg) = ch.wait().await {
                if so.len() + se.len() > MAX_OUTPUT {
                    return Err(SshError::Channel(
                        "command output is larger than 16 MB".into(),
                    ));
                }
                match msg {
                    ChannelMsg::Data { data } => so.extend_from_slice(&data),
                    ChannelMsg::ExtendedData { data, .. } => se.extend_from_slice(&data),
                    ChannelMsg::ExitStatus { exit_status } => out.code = Some(exit_status),
                    _ => {}
                }
            }
            out.stdout = String::from_utf8_lossy(&so).into_owned();
            out.stderr = String::from_utf8_lossy(&se).into_owned();
            Ok::<_, SshError>(out)
        };
        tokio::time::timeout(Duration::from_secs(timeout_secs), run)
            .await
            .map_err(|_| SshError::CommandTimeout(timeout_secs))?
    }

    /// Opens an interactive shell with a PTY. The caller owns the channel:
    /// read with `wait()`, write with `data()`, resize with `window_change()`.
    pub async fn open_shell(
        &self,
        cols: u32,
        rows: u32,
    ) -> Result<russh::Channel<client::Msg>, SshError> {
        let ch = self
            .handle
            .channel_open_session()
            .await
            .map_err(|e| SshError::Channel(e.to_string()))?;
        ch.request_pty(true, "xterm-256color", cols, rows, 0, 0, &[])
            .await
            .map_err(|e| SshError::Channel(e.to_string()))?;
        ch.request_shell(true)
            .await
            .map_err(|e| SshError::Channel(e.to_string()))?;
        Ok(ch)
    }

    pub async fn open_sftp(&self) -> Result<russh_sftp::client::SftpSession, SshError> {
        let ch = self
            .handle
            .channel_open_session()
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))?;
        ch.request_subsystem(true, "sftp")
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))?;
        russh_sftp::client::SftpSession::new(ch.into_stream())
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))
    }

    pub fn is_closed(&self) -> bool {
        self.handle.is_closed()
    }

    pub async fn disconnect(&self) {
        // Best effort: the peer may already be gone.
        let _ = self
            .handle
            .disconnect(Disconnect::ByApplication, "", "en")
            .await;
    }
}

fn expand_home(p: &str) -> std::path::PathBuf {
    if let Some(rest) = p.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            return std::path::Path::new(&home).join(rest);
        }
    }
    std::path::PathBuf::from(p)
}

async fn authenticate(
    handle: &mut Handle<Client>,
    server: &Server,
    secrets: &AuthSecrets,
) -> Result<bool, SshError> {
    let auth_err = |e: String| SshError::Auth(e);
    let user = server.user.clone();
    match &server.auth {
        Auth::Password { .. } => {
            let pw = secrets
                .password
                .as_ref()
                .ok_or_else(|| SshError::MissingSecret("password".into()))?;
            let r = handle
                .authenticate_password(user, pw.expose())
                .await
                .map_err(|e| auth_err(e.to_string()))?;
            Ok(r.success())
        }
        Auth::Key { path, .. } => {
            let key = keys::load_secret_key(
                expand_home(path),
                secrets.key_passphrase.as_ref().map(|s| s.expose()),
            )
            .map_err(|e| auth_err(format!("cannot load key {path}: {e}")))?;
            let hash = handle
                .best_supported_rsa_hash()
                .await
                .map_err(|e| auth_err(e.to_string()))?
                .flatten();
            let r = handle
                .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
                .await
                .map_err(|e| auth_err(e.to_string()))?;
            Ok(r.success())
        }
        Auth::Certificate {
            key_path,
            cert_path,
            ..
        } => {
            let key = keys::load_secret_key(
                expand_home(key_path),
                secrets.key_passphrase.as_ref().map(|s| s.expose()),
            )
            .map_err(|e| auth_err(format!("cannot load key {key_path}: {e}")))?;
            let cert = keys::load_openssh_certificate(expand_home(cert_path))
                .map_err(|e| auth_err(format!("cannot load certificate {cert_path}: {e}")))?;
            let hash = handle
                .best_supported_rsa_hash()
                .await
                .map_err(|e| auth_err(e.to_string()))?
                .flatten();
            let r = handle
                .authenticate_openssh_cert(
                    user,
                    PrivateKeyWithHashAlg::new(Arc::new(key), hash),
                    cert,
                )
                .await
                .map_err(|e| auth_err(e.to_string()))?;
            Ok(r.success())
        }
        Auth::Agent => {
            // Unix: the agent socket from SSH_AUTH_SOCK. Windows: the OpenSSH agent named pipe.
            #[cfg(unix)]
            let mut agent = keys::agent::client::AgentClient::connect_env()
                .await
                .map_err(|e| auth_err(format!("SSH agent unavailable: {e}")))?;
            #[cfg(windows)]
            let mut agent = keys::agent::client::AgentClient::connect_named_pipe(
                r"\\.\pipe\openssh-ssh-agent",
            )
            .await
            .map_err(|e| {
                auth_err(format!(
                    "SSH agent unavailable (is the OpenSSH Authentication Agent service running?): {e}"
                ))
            })?;
            let ids = agent
                .request_identities()
                .await
                .map_err(|e| auth_err(e.to_string()))?;
            if ids.is_empty() {
                return Err(auth_err("the SSH agent holds no identity".into()));
            }
            let hash = handle
                .best_supported_rsa_hash()
                .await
                .map_err(|e| auth_err(e.to_string()))?
                .flatten();
            for id in ids {
                if let keys::agent::AgentIdentity::PublicKey { key, .. } = id {
                    let r = handle
                        .authenticate_publickey_with(user.clone(), key, hash, &mut agent)
                        .await
                        .map_err(|e| auth_err(e.to_string()))?;
                    if r.success() {
                        return Ok(true);
                    }
                }
            }
            Ok(false)
        }
    }
}
