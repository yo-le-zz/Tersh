//! SSH transport for Tersh: connection, authentication, strict host key
//! verification, command execution, interactive shells and SFTP.

pub mod error;
pub mod session;
pub mod sftp;
pub mod sync;
pub mod transfer;
pub mod tunnel;

pub use error::SshError;
pub use session::{AuthSecrets, ExecOutput, Session};
pub mod shell;
pub use russh_sftp::client::SftpSession;
pub use shell::{ShellCmd, ShellEvent};
