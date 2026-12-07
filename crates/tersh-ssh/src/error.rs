#[derive(Debug, thiserror::Error)]
pub enum SshError {
    #[error("connection failed: {0}")]
    Connect(String),
    #[error("connection timed out after {0}s")]
    Timeout(u64),
    /// The host was never seen. The caller must show the fingerprint and
    /// only retry after an explicit user confirmation.
    #[error("unknown host key for {host}:{port} ({algo} {fingerprint})")]
    HostKeyUnknown {
        host: String,
        port: u16,
        algo: String,
        fingerprint: String,
    },
    /// A different key than the stored one: possible interception.
    #[error("HOST KEY CHANGED for {host}:{port}: stored {stored}, received {fingerprint}")]
    HostKeyChanged {
        host: String,
        port: u16,
        algo: String,
        fingerprint: String,
        stored: String,
    },
    #[error("authentication failed: {0}")]
    Auth(String),
    #[error("missing secret: {0}")]
    MissingSecret(String),
    #[error("channel error: {0}")]
    Channel(String),
    #[error("command timed out after {0}s")]
    CommandTimeout(u64),
    #[error("sftp error: {0}")]
    Sftp(String),
}
