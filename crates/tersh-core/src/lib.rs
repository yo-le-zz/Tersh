//! Tersh core: configuration, data model, secrets, themes, metrics,
//! plugin manifests and repository catalogs. No network, no UI.

pub mod admin;
pub mod agent;
pub mod alerts;
pub mod audit;
pub mod b64;
pub mod backup;
pub mod cast;
pub mod config;
pub mod dircmp;
pub mod discovery;
pub mod error;
pub mod history;
pub mod keybindings;
pub mod keyscan;
pub mod keystore;
pub mod known_hosts;
pub mod metrics;
pub mod model;
pub mod netguard;
pub mod paths;
pub mod plugin;
pub mod pluginvault;
pub mod repo;
pub mod runbook;
pub mod signing;
pub mod ssh_config;
pub mod syncplan;
pub mod theme;
pub mod themes_data;
pub mod tpm;
pub mod vault;
pub mod version;

pub use error::{Error, Result};
pub use paths::Paths;

/// Version of the plugin API exposed by this build of Tersh.
pub const PLUGIN_API_VERSION: &str = "1.1.0";
