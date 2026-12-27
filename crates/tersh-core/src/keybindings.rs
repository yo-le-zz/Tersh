//! Configurable key bindings for global actions.

use crate::{Error, Result};
use std::collections::BTreeMap;

pub const ACTIONS: &[(&str, &str, &str)] = &[
    ("quit", "q", "quit Tersh"),
    ("help", "?", "show help"),
    ("next_screen", "tab", "next screen"),
    ("prev_screen", "shift+tab", "previous screen"),
    (
        "palette",
        "ctrl+p",
        "open the command palette / global search",
    ),
    ("search", "/", "search servers"),
    ("add_server", "a", "add a server"),
    ("connect", "enter", "connect to the selected server"),
    ("move_up", "k", "move up"),
    ("move_down", "j", "move down"),
    ("actions", ".", "plugin actions of this screen (also F10)"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeySpec {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: String,
}

impl KeySpec {
    pub fn parse(s: &str) -> Result<Self> {
        let mut spec = KeySpec {
            ctrl: false,
            alt: false,
            shift: false,
            key: String::new(),
        };
        let parts: Vec<String> = s.split('+').map(|p| p.trim().to_lowercase()).collect();
        for (i, p) in parts.iter().enumerate() {
            match p.as_str() {
                "ctrl" if i + 1 < parts.len() => spec.ctrl = true,
                "alt" if i + 1 < parts.len() => spec.alt = true,
                "shift" if i + 1 < parts.len() => spec.shift = true,
                "" => return Err(Error::Invalid(format!("invalid key '{s}'"))),
                k => {
                    if !spec.key.is_empty() {
                        return Err(Error::Invalid(format!("invalid key '{s}'")));
                    }
                    let named = [
                        "enter",
                        "tab",
                        "esc",
                        "space",
                        "up",
                        "down",
                        "left",
                        "right",
                        "backspace",
                        "delete",
                        "home",
                        "end",
                        "pageup",
                        "pagedown",
                    ];
                    let f = k
                        .strip_prefix('f')
                        .and_then(|n| n.parse::<u8>().ok())
                        .is_some_and(|n| (1..=12).contains(&n));
                    if k.chars().count() == 1 || named.contains(&k) || f {
                        spec.key = k.to_string();
                    } else {
                        return Err(Error::Invalid(format!("unknown key '{k}'")));
                    }
                }
            }
        }
        if spec.key.is_empty() {
            return Err(Error::Invalid(format!("invalid key '{s}'")));
        }
        Ok(spec)
    }
}

/// Defaults overridden by `overrides`; unknown actions and conflicting keys are rejected.
pub fn resolve(overrides: &BTreeMap<String, String>) -> Result<BTreeMap<String, KeySpec>> {
    let mut out = BTreeMap::new();
    for (name, default, _) in ACTIONS {
        let raw = overrides.get(*name).map(String::as_str).unwrap_or(default);
        out.insert(name.to_string(), KeySpec::parse(raw)?);
    }
    for k in overrides.keys() {
        if !ACTIONS.iter().any(|(n, _, _)| n == k) {
            return Err(Error::Invalid(format!("unknown action '{k}'")));
        }
    }
    let mut seen: BTreeMap<String, &String> = BTreeMap::new();
    for (name, spec) in &out {
        let id = format!("{}{}{}{}", spec.ctrl, spec.alt, spec.shift, spec.key);
        if let Some(other) = seen.insert(id, name) {
            return Err(Error::Invalid(format!(
                "'{other}' and '{name}' use the same key"
            )));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_keys() {
        let k = KeySpec::parse("Ctrl+Shift+P").unwrap();
        assert!(k.ctrl && k.shift && !k.alt && k.key == "p");
        assert_eq!(KeySpec::parse("F5").unwrap().key, "f5");
        assert!(KeySpec::parse("").is_err());
        assert!(KeySpec::parse("ctrl+").is_err());
        assert!(KeySpec::parse("a+b").is_err());
        assert!(KeySpec::parse("hyper").is_err());
    }

    #[test]
    fn defaults_are_consistent_and_overridable() {
        assert_eq!(resolve(&BTreeMap::new()).unwrap().len(), ACTIONS.len());
        let mut o = BTreeMap::new();
        o.insert("quit".to_string(), "ctrl+q".to_string());
        assert_eq!(resolve(&o).unwrap()["quit"].key, "q");
        o.insert("help".to_string(), "ctrl+q".to_string());
        assert!(resolve(&o).is_err(), "conflict");
        let mut bad = BTreeMap::new();
        bad.insert("nope".to_string(), "x".to_string());
        assert!(resolve(&bad).is_err());
    }
}
