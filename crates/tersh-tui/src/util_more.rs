//! Small pure helpers added for the admin, files and terminal modules.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::path::PathBuf;
use tersh_core::keybindings::KeySpec;

/// Minimal base64 encoder (used for the OSC 52 clipboard sequence).
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Terminals paste a dropped file as a (possibly quoted) path.
pub fn dropped_paths(text: &str) -> Vec<PathBuf> {
    let t = text.trim();
    let mut out = Vec::new();
    for line in t.lines() {
        let l = line.trim().trim_matches(|c| c == '"' || c == '\'');
        let l = l.strip_prefix("file://").unwrap_or(l);
        let l = l.replace("\\ ", " ");
        if !l.is_empty() {
            out.push(PathBuf::from(l));
        }
    }
    out
}

pub fn key_spec_of(k: &KeyEvent) -> Option<KeySpec> {
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    let alt = k.modifiers.contains(KeyModifiers::ALT);
    let mut shift = k.modifiers.contains(KeyModifiers::SHIFT);
    let key = match k.code {
        KeyCode::Char(' ') => "space".to_string(),
        KeyCode::Char(c) => {
            if c.is_uppercase() {
                shift = true;
            }
            c.to_lowercase().to_string()
        }
        KeyCode::Enter => "enter".into(),
        KeyCode::Tab => "tab".into(),
        KeyCode::BackTab => {
            shift = true;
            "tab".into()
        }
        KeyCode::Esc => "esc".into(),
        KeyCode::Up => "up".into(),
        KeyCode::Down => "down".into(),
        KeyCode::Left => "left".into(),
        KeyCode::Right => "right".into(),
        KeyCode::Backspace => "backspace".into(),
        KeyCode::Delete => "delete".into(),
        KeyCode::Home => "home".into(),
        KeyCode::End => "end".into(),
        KeyCode::PageUp => "pageup".into(),
        KeyCode::PageDown => "pagedown".into(),
        KeyCode::F(n) => format!("f{n}"),
        _ => return None,
    };
    Some(KeySpec {
        ctrl,
        alt,
        shift,
        key,
    })
}

pub fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max.saturating_sub(1)).collect::<String>() + "…"
    }
}

pub fn fmt_time(unix: u64) -> String {
    let secs = tersh_core::history::now().saturating_sub(unix);
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86399 => format!("{} h ago", secs / 3600),
        _ => format!("{} d ago", secs / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn dropped_paths_are_unquoted() {
        assert_eq!(
            dropped_paths("'/tmp/a b.txt'"),
            vec![PathBuf::from("/tmp/a b.txt")]
        );
        assert_eq!(dropped_paths("/tmp/x\\ y"), vec![PathBuf::from("/tmp/x y")]);
        assert_eq!(dropped_paths("file:///tmp/z\n\"/tmp/q\"").len(), 2);
        assert!(dropped_paths("  ").is_empty());
    }

    #[test]
    fn key_specs() {
        let k = KeyEvent::new(KeyCode::Char('P'), KeyModifiers::CONTROL);
        let s = key_spec_of(&k).unwrap();
        assert!(s.ctrl && s.shift && s.key == "p");
        assert_eq!(
            key_spec_of(&KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT))
                .unwrap()
                .key,
            "tab"
        );
        assert!(key_spec_of(&KeyEvent::new(KeyCode::Null, KeyModifiers::NONE)).is_none());
    }

    #[test]
    fn clipping() {
        assert_eq!(clip("abcdef", 4), "abc…");
        assert_eq!(clip("ab", 4), "ab");
    }
}
