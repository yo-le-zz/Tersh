//! Plugin management and runtime.
//!
//! A plugin is a separate process speaking JSON lines on stdin/stdout. Tersh
//! checks every request against the permissions granted by the user before it
//! reaches the application, so a plugin can never touch secrets or run
//! operations it was not granted.

pub mod dev;
pub mod host;
pub mod install;
pub mod store;

pub use host::{PluginCall, PluginHandle};
pub use store::{Installed, Store};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Core(#[from] tersh_core::Error),
    #[error("plugin I/O error: {0}")]
    Io(String),
    #[error("plugin '{0}' failed: {1}")]
    Runtime(String, String),
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn io<T: std::fmt::Display>(e: T) -> Error {
    Error::Io(e.to_string())
}
