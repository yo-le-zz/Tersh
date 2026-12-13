//! Themes: a small TOML file describing named colors. Loaded from the themes
//! directory; validated strictly so a broken theme can never break the UI.

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theme {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    /// Tersh version range this theme supports, e.g. ">=1.0.0,<2.0.0".
    #[serde(default = "any_version")]
    pub tersh: String,
    pub colors: Colors,
}

fn any_version() -> String {
    ">=1.0.0".into()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Colors {
    pub background: String,
    pub foreground: String,
    pub accent: String,
    pub muted: String,
    pub success: String,
    pub warning: String,
    pub error: String,
    pub border: String,
    pub selection: String,
}

/// Parses `#rrggbb`.
pub fn parse_hex(s: &str) -> Result<(u8, u8, u8)> {
    let h = s.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii());
    let bad = || Error::Invalid(format!("invalid color '{s}' (expected #rrggbb)"));
    let h = h.ok_or_else(bad)?;
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).map_err(|_| bad());
    Ok((p(0)?, p(2)?, p(4)?))
}

pub const ROLE_NAMES: [&str; 9] = [
    "background",
    "foreground",
    "accent",
    "muted",
    "success",
    "warning",
    "error",
    "border",
    "selection",
];

impl Colors {
    pub fn get(&self, i: usize) -> &str {
        match i {
            0 => &self.background,
            1 => &self.foreground,
            2 => &self.accent,
            3 => &self.muted,
            4 => &self.success,
            5 => &self.warning,
            6 => &self.error,
            7 => &self.border,
            _ => &self.selection,
        }
    }

    pub fn set(&mut self, i: usize, hex: String) {
        match i {
            0 => self.background = hex,
            1 => self.foreground = hex,
            2 => self.accent = hex,
            3 => self.muted = hex,
            4 => self.success = hex,
            5 => self.warning = hex,
            6 => self.error = hex,
            7 => self.border = hex,
            _ => self.selection = hex,
        }
    }

    /// Builds colors from a JSON object with the nine role names (all required, `#rrggbb`).
    pub fn from_json(v: &serde_json::Value) -> Result<Colors> {
        let mut c = Colors {
            background: String::new(),
            foreground: String::new(),
            accent: String::new(),
            muted: String::new(),
            success: String::new(),
            warning: String::new(),
            error: String::new(),
            border: String::new(),
            selection: String::new(),
        };
        for (i, role) in ROLE_NAMES.iter().enumerate() {
            let hex = v
                .get(role)
                .and_then(|x| x.as_str())
                .ok_or_else(|| Error::Invalid(format!("missing color '{role}'")))?;
            parse_hex(hex)?;
            c.set(i, hex.to_lowercase());
        }
        Ok(c)
    }

    pub fn to_json(&self) -> serde_json::Value {
        let mut m = serde_json::Map::new();
        for (i, role) in ROLE_NAMES.iter().enumerate() {
            m.insert(
                (*role).to_string(),
                serde_json::Value::String(self.get(i).to_string()),
            );
        }
        serde_json::Value::Object(m)
    }
}

fn luminance(hex: &str) -> f64 {
    let (r, g, b) = parse_hex(hex).unwrap_or((0, 0, 0));
    let f = |c: u8| {
        let c = c as f64 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
}

/// WCAG contrast ratio between two `#rrggbb` colors (1.0 to 21.0).
pub fn contrast(a: &str, b: &str) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// File-name friendly version of a theme name.
pub fn slug(name: &str) -> String {
    let s: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    s.trim_matches('-').to_string()
}

impl Theme {
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty()
            || self.name.contains(['/', '\\'])
            || self.name.contains("..")
        {
            return Err(Error::Invalid("invalid theme name".into()));
        }
        crate::version::Version::parse(&self.version)?;
        let c = &self.colors;
        for v in [
            &c.background,
            &c.foreground,
            &c.accent,
            &c.muted,
            &c.success,
            &c.warning,
            &c.error,
            &c.border,
            &c.selection,
        ] {
            parse_hex(v)?;
        }
        Ok(())
    }

    pub fn check_compat(&self, tersh_version: &str) -> Result<()> {
        if crate::version::satisfies(tersh_version, &self.tersh)? {
            Ok(())
        } else {
            Err(Error::Incompatible(format!(
                "theme '{}' requires Tersh {}",
                self.name, self.tersh
            )))
        }
    }

    pub fn from_toml(s: &str) -> Result<Self> {
        let t: Theme =
            toml::from_str(s).map_err(|e| Error::Invalid(format!("theme parse error: {e}")))?;
        t.validate()?;
        Ok(t)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let s = std::fs::read_to_string(path).map_err(|e| Error::io(path, e))?;
        Self::from_toml(&s)
    }

    pub fn to_toml(&self) -> Result<String> {
        toml::to_string_pretty(self).map_err(|e| Error::Invalid(e.to_string()))
    }

    pub fn builtin() -> Vec<Theme> {
        let mk = |name: &str, author: &str, c: [&str; 9]| Theme {
            name: name.into(),
            version: "1.0.0".into(),
            author: author.into(),
            tersh: any_version(),
            colors: Colors {
                background: c[0].into(),
                foreground: c[1].into(),
                accent: c[2].into(),
                muted: c[3].into(),
                success: c[4].into(),
                warning: c[5].into(),
                error: c[6].into(),
                border: c[7].into(),
                selection: c[8].into(),
            },
        };
        let mut v = vec![
            mk(
                "tersh-dark",
                "yolezz",
                [
                    "#11131a", "#d7dae0", "#5ac8fa", "#7a8194", "#7bd88f", "#f5c451", "#ff6b6b",
                    "#2b3040", "#26304a",
                ],
            ),
            mk(
                "tersh-light",
                "yolezz",
                [
                    "#fafafa", "#24292f", "#0969da", "#6e7781", "#1a7f37", "#9a6700", "#cf222e",
                    "#d0d7de", "#ddf4ff",
                ],
            ),
        ];
        v.extend(
            crate::themes_data::EXTRA
                .iter()
                .map(|(n, a, c)| mk(n, a, *c)),
        );
        v
    }

    /// Looks a theme up among built-ins and files in `dir`.
    pub fn find(name: &str, dir: &Path) -> Theme {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                if e.path().extension().is_some_and(|x| x == "toml") {
                    if let Ok(t) = Theme::load(&e.path()) {
                        if t.name == name {
                            return t;
                        }
                    }
                }
            }
        }
        Self::builtin()
            .into_iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| Self::builtin().remove(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_are_valid() {
        for t in Theme::builtin() {
            t.validate().unwrap();
        }
    }

    #[test]
    fn roundtrip() {
        let t = Theme::builtin().remove(0);
        assert_eq!(Theme::from_toml(&t.to_toml().unwrap()).unwrap(), t);
    }

    #[test]
    fn rejects_bad_color_and_name() {
        assert!(parse_hex("#12345").is_err());
        assert!(parse_hex("123456").is_err());
        assert!(parse_hex("#gggggg").is_err());
        let mut t = Theme::builtin().remove(0);
        t.name = "../evil".into();
        assert!(t.validate().is_err());
    }

    #[test]
    fn contrast_and_slug() {
        assert!((contrast("#000000", "#ffffff") - 21.0).abs() < 0.01);
        assert!(contrast("#777777", "#777777") < 1.01);
        assert_eq!(slug("My Theme!"), "my-theme");
        let t = Theme::builtin().remove(0);
        assert_eq!(Colors::from_json(&t.colors.to_json()).unwrap(), t.colors);
        assert!(Colors::from_json(&serde_json::json!({"background": "#000000"})).is_err());
    }

    #[test]
    fn compat_range() {
        let mut t = Theme::builtin().remove(0);
        t.tersh = ">=2.0.0".into();
        assert!(t.check_compat("1.0.0").is_err());
    }
}
