//! Theme maker: edit the nine colors of a theme with live feedback. The whole
//! interface is re-colored while you edit, because the draft is the active theme.

use crate::app::{App, Modal, PromptKind, Screen};
use crate::ui::{block, Pal};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Gauge, List, ListItem, Paragraph};
use ratatui::Frame;
use tersh_core::theme::{contrast, parse_hex, slug, Theme, ROLE_NAMES};

pub struct Maker {
    pub theme: Theme,
    pub role: usize,
    /// 0 = red, 1 = green, 2 = blue.
    pub chan: usize,
}

pub fn adjust(hex: &str, chan: usize, delta: i32) -> String {
    let (r, g, b) = parse_hex(hex).unwrap_or((0, 0, 0));
    let mut c = [r as i32, g as i32, b as i32];
    c[chan.min(2)] = (c[chan.min(2)] + delta).clamp(0, 255);
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

pub fn rating(ratio: f64) -> &'static str {
    if ratio >= 7.0 {
        "AAA"
    } else if ratio >= 4.5 {
        "AA"
    } else if ratio >= 3.0 {
        "large text only"
    } else {
        "too low"
    }
}

impl App {
    pub fn maker_open(&mut self, base: Option<Theme>) {
        let mut t = base.unwrap_or_else(|| self.current_theme());
        t.name = format!("my-{}", t.name.trim_start_matches("my-"));
        t.author = "you".into();
        self.maker = Some(Maker {
            theme: t,
            role: 0,
            chan: 0,
        });
        self.goto(Screen::Themes);
    }

    /// Returns true when the key was consumed by the maker.
    pub fn maker_key(&mut self, k: KeyEvent) -> bool {
        let Some(m) = self.maker.as_mut() else {
            return false;
        };
        let step = if k.modifiers.contains(KeyModifiers::SHIFT) {
            16
        } else {
            1
        };
        match k.code {
            KeyCode::Esc => self.maker = None,
            KeyCode::Up | KeyCode::Char('k') => m.role = (m.role + 8) % 9,
            KeyCode::Down | KeyCode::Char('j') => m.role = (m.role + 1) % 9,
            KeyCode::Tab => m.chan = (m.chan + 1) % 3,
            KeyCode::Char('r') => m.chan = 0,
            KeyCode::Char('g') => m.chan = 1,
            KeyCode::Char('b') => m.chan = 2,
            KeyCode::Left
            | KeyCode::Char('h')
            | KeyCode::Right
            | KeyCode::Char('l')
            | KeyCode::Char('+')
            | KeyCode::Char('-')
            | KeyCode::Char('=') => {
                let d = if matches!(
                    k.code,
                    KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('-')
                ) {
                    -step
                } else {
                    step
                };
                let new = adjust(m.theme.colors.get(m.role), m.chan, d);
                m.theme.colors.set(m.role, new);
            }
            KeyCode::Char('H') | KeyCode::Enter => {
                let cur = m.theme.colors.get(m.role).to_string();
                let role = ROLE_NAMES[m.role];
                self.modal = Modal::Prompt {
                    title: format!("Hex color for {role} (#rrggbb)"),
                    input: cur,
                    kind: PromptKind::MakerHex,
                };
            }
            KeyCode::Char('s') => {
                let name = m.theme.name.clone();
                self.modal = Modal::Prompt {
                    title: "Theme name (saved in your themes folder)".into(),
                    input: name,
                    kind: PromptKind::MakerSave,
                };
            }
            _ => {}
        }
        true
    }

    pub fn maker_set_hex(&mut self, input: &str) {
        let hex = if input.starts_with('#') {
            input.to_lowercase()
        } else {
            format!("#{}", input.to_lowercase())
        };
        if parse_hex(&hex).is_err() {
            self.notify("expected a color like #1a2b3c", true);
            return;
        }
        if let Some(m) = self.maker.as_mut() {
            let role = m.role;
            m.theme.colors.set(role, hex);
        }
    }

    pub fn maker_save(&mut self, name: &str) {
        let Some(m) = self.maker.as_ref() else { return };
        let mut t = m.theme.clone();
        t.name = name.trim().to_string();
        let file = slug(&t.name);
        if file.is_empty() || Theme::builtin().iter().any(|b| b.name == t.name) {
            self.notify(
                "choose a different name (built-in theme names are reserved)",
                true,
            );
            return;
        }
        let res = t.validate().and_then(|_| t.to_toml()).and_then(|s| {
            std::fs::create_dir_all(self.paths.themes_dir())
                .map_err(|e| tersh_core::Error::io(self.paths.themes_dir(), e))?;
            tersh_core::paths::write_private(
                &self.paths.themes_dir().join(format!("{file}.toml")),
                s.as_bytes(),
            )
        });
        match res {
            Ok(()) => {
                self.config.theme = t.name.clone();
                self.maker = None;
                self.reload_themes();
                self.save_config();
                self.notify(format!("theme '{}' saved and applied", t.name), false);
            }
            Err(e) => self.notify(e.to_string(), true),
        }
    }
}

pub fn view(f: &mut Frame, app: &App, area: Rect, p: &Pal) {
    let Some(m) = app.maker.as_ref() else { return };
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(48), Constraint::Percentage(52)])
        .split(area);
    let items: Vec<ListItem> = ROLE_NAMES
        .iter()
        .enumerate()
        .map(|(i, role)| {
            let hex = m.theme.colors.get(i);
            let (r, g, b) = parse_hex(hex).unwrap_or((0, 0, 0));
            let ch = |n: usize, v: u8| {
                if i == m.role && m.chan == n {
                    format!("[{v:>3}]")
                } else {
                    format!(" {v:>3} ")
                }
            };
            ListItem::new(Line::from(vec![
                Span::styled("██ ", Style::default().fg(crate::ui::rgb(hex))),
                Span::raw(format!(
                    "{role:<11} {hex}  R{} G{} B{}",
                    ch(0, r),
                    ch(1, g),
                    ch(2, b)
                )),
            ]))
        })
        .collect();
    let mut state = ratatui::widgets::ListState::default().with_selected(Some(m.role));
    let parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(11), Constraint::Length(6)])
        .split(cols[0]);
    f.render_stateful_widget(
        List::new(items)
            .block(block(format!(" Theme maker — {} ", m.theme.name), p))
            .highlight_style(Style::default().bg(p.sel)),
        parts[0],
        &mut state,
    );
    let c = &m.theme.colors;
    let line = |label: &str, a: &str, b: &str| {
        let r = contrast(a, b);
        Line::from(format!("{label:<22} {r:>5.1}:1  {}", rating(r)))
    };
    f.render_widget(
        Paragraph::new(vec![
            line("text on background", &c.foreground, &c.background),
            line("accent on background", &c.accent, &c.background),
            line("error on background", &c.error, &c.background),
            line("muted on background", &c.muted, &c.background),
            Line::styled("↑/↓ role · ←/→ ±1 (Shift ±16) · Tab or r/g/b channel · H hex · s save · Esc cancel", Style::default().fg(p.muted)),
        ])
        .block(block(" Readability (WCAG) ", p)),
        parts[1],
    );
    // The preview is the interface itself (already drawn with the draft); this panel adds typical widgets.
    let right = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(7),
            Constraint::Min(4),
        ])
        .split(cols[1]);
    f.render_widget(
        Gauge::default()
            .ratio(0.62)
            .gauge_style(Style::default().fg(p.ok).bg(p.border))
            .label("CPU 62%")
            .block(block(" Gauge ", p)),
        right[0],
    );
    let list = vec![
        ListItem::new("  web-01   10.0.0.5"),
        ListItem::new("● db-01    10.0.0.6").style(Style::default().bg(p.sel)),
        ListItem::new("  cache-01 10.0.0.7").style(Style::default().fg(p.muted)),
    ];
    f.render_widget(
        List::new(list).block(block(" List with selection ", p)),
        right[1],
    );
    f.render_widget(
        Paragraph::new(vec![
            Line::styled("✔ success: service restarted", Style::default().fg(p.ok)),
            Line::styled("⚠ warning: disk at 82%", Style::default().fg(p.warn)),
            Line::styled("✘ error: connection refused", Style::default().fg(p.err)),
            Line::styled(
                "accent text and links",
                Style::default().fg(p.accent).add_modifier(Modifier::BOLD),
            ),
            Line::styled("muted hint text", Style::default().fg(p.muted)),
        ])
        .block(block(" Status colors ", p)),
        right[2],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_adjustment_is_clamped() {
        assert_eq!(adjust("#102030", 0, 5), "#152030");
        assert_eq!(adjust("#fffffe", 2, 10), "#ffffff");
        assert_eq!(adjust("#000000", 1, -9), "#000000");
        assert_eq!(adjust("garbage", 0, 3), "#030000");
    }

    #[test]
    fn contrast_ratings() {
        assert_eq!(rating(21.0), "AAA");
        assert_eq!(rating(5.0), "AA");
        assert_eq!(rating(3.2), "large text only");
        assert_eq!(rating(1.2), "too low");
    }
}
