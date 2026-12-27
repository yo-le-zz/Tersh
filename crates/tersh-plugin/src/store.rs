//! Installed plugins: discovery, enable/disable, grants, dependencies.

use crate::{io, Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tersh_core::plugin::{Grants, Manifest, Permission};

#[derive(Debug, Clone)]
pub struct Installed {
    pub manifest: Manifest,
    pub dir: PathBuf,
    pub enabled: bool,
    pub grants: Grants,
    /// Why the plugin cannot run right now (API or dependency mismatch).
    pub problem: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct State {
    #[serde(default)]
    enabled: BTreeMap<String, bool>,
    #[serde(default)]
    grants: BTreeMap<String, Grants>,
}

pub struct Store {
    pub dir: PathBuf,
    state_file: PathBuf,
}

impl Store {
    pub fn new(plugins_dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(plugins_dir).map_err(io)?;
        Ok(Self {
            dir: plugins_dir.to_path_buf(),
            state_file: plugins_dir.join("state.toml"),
        })
    }

    fn load_state(&self) -> State {
        std::fs::read_to_string(&self.state_file)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save_state(&self, st: &State) -> Result<()> {
        let s = toml::to_string_pretty(st).map_err(|e| Error::Invalid(e.to_string()))?;
        tersh_core::paths::write_private(&self.state_file, s.as_bytes())?;
        Ok(())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn list(&self) -> Vec<Installed> {
        let st = self.load_state();
        let mut found: Vec<(Manifest, PathBuf)> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                let p = e.path();
                if !p.is_dir() {
                    continue;
                }
                if let Ok(text) = std::fs::read_to_string(p.join("plugin.toml")) {
                    if let Ok(m) = Manifest::from_toml(&text) {
                        // The folder name must be the plugin id: no impersonation by renaming.
                        if p.file_name().and_then(|n| n.to_str()) == Some(m.id.as_str()) {
                            found.push((m, p));
                        }
                    }
                }
            }
        }
        found.sort_by(|a, b| a.0.id.cmp(&b.0.id));
        let versions: Vec<(String, String)> = found
            .iter()
            .map(|(m, _)| (m.id.clone(), m.version.clone()))
            .collect();
        found
            .into_iter()
            .map(|(m, dir)| {
                let problem = m
                    .check_api()
                    .and_then(|_| m.check_dependencies(&versions))
                    .err()
                    .map(|e| e.to_string());
                let enabled = st.enabled.get(&m.id).copied().unwrap_or(false);
                let grants = st.grants.get(&m.id).cloned().unwrap_or_default();
                Installed {
                    manifest: m,
                    dir,
                    enabled,
                    grants,
                    problem,
                }
            })
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<Installed> {
        self.list().into_iter().find(|p| p.manifest.id == id)
    }

    /// Enabling grants exactly the permissions the user approved (a subset of the manifest).
    pub fn enable(&self, id: &str, approved: &[Permission]) -> Result<()> {
        let p = self
            .get(id)
            .ok_or_else(|| Error::Invalid(format!("plugin '{id}' is not installed")))?;
        if let Some(problem) = &p.problem {
            return Err(Error::Invalid(problem.clone()));
        }
        let mut st = self.load_state();
        let granted: Grants = Grants(
            approved
                .iter()
                .copied()
                .filter(|a| p.manifest.permissions.contains(a))
                .collect(),
        );
        st.grants.insert(id.to_string(), granted);
        st.enabled.insert(id.to_string(), true);
        self.save_state(&st)
    }

    pub fn disable(&self, id: &str) -> Result<()> {
        let mut st = self.load_state();
        st.enabled.insert(id.to_string(), false);
        self.save_state(&st)
    }

    pub fn uninstall(&self, id: &str) -> Result<()> {
        let p = self
            .get(id)
            .ok_or_else(|| Error::Invalid(format!("plugin '{id}' is not installed")))?;
        // Refuse to break other installed plugins.
        for o in self.list() {
            if o.manifest.id != id && o.manifest.dependencies.iter().any(|d| d.id == id) {
                return Err(Error::Invalid(format!(
                    "'{}' depends on '{id}'",
                    o.manifest.id
                )));
            }
        }
        std::fs::remove_dir_all(&p.dir).map_err(io)?;
        let mut st = self.load_state();
        st.enabled.remove(id);
        st.grants.remove(id);
        self.save_state(&st)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn make(dir: &Path, id: &str, extra: &str) {
        let d = dir.join(id);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("plugin.toml"), format!("id='{id}'\nname='{id}'\nversion='1.0.0'\napi='>=1.0.0,<2.0.0'\nentry='run.sh'\npermissions=['ui','metrics']\n{extra}")).unwrap();
    }

    #[test]
    fn lifecycle_and_grants() {
        let t = tempfile::tempdir().unwrap();
        let s = Store::new(t.path()).unwrap();
        make(t.path(), "alpha", "");
        let p = s.get("alpha").unwrap();
        assert!(!p.enabled && p.grants.0.is_empty());
        s.enable("alpha", &[Permission::Ui, Permission::SshExec])
            .unwrap();
        let p = s.get("alpha").unwrap();
        assert!(p.enabled && p.grants.allows(Permission::Ui));
        assert!(
            !p.grants.allows(Permission::SshExec),
            "cannot grant what the manifest did not request"
        );
        s.disable("alpha").unwrap();
        assert!(!s.get("alpha").unwrap().enabled);
        s.uninstall("alpha").unwrap();
        assert!(s.get("alpha").is_none());
    }

    #[test]
    fn dependencies_block_enable_and_uninstall() {
        let t = tempfile::tempdir().unwrap();
        let s = Store::new(t.path()).unwrap();
        make(
            t.path(),
            "child",
            "dependencies=[{ id='base', version='>=1.0.0' }]\n",
        );
        assert!(s.get("child").unwrap().problem.is_some());
        assert!(s.enable("child", &[]).is_err());
        make(t.path(), "base", "");
        assert!(s.get("child").unwrap().problem.is_none());
        assert!(s.uninstall("base").is_err(), "child depends on it");
    }

    #[test]
    fn folder_name_must_match_id() {
        let t = tempfile::tempdir().unwrap();
        let s = Store::new(t.path()).unwrap();
        make(t.path(), "real", "");
        std::fs::rename(t.path().join("real"), t.path().join("fake")).unwrap();
        assert!(s.list().is_empty());
    }
}
