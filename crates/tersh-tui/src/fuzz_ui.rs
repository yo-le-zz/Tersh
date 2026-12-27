//! The interface must draw and react at any size, on every screen, without panic.

use crate::app::{App, Screen};
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use tersh_core::paths::Paths;
use tersh_testutil::Rng;

fn key(r: &mut Rng) -> KeyEvent {
    const KEYS: &[KeyCode] = &[
        KeyCode::Enter,
        KeyCode::Esc,
        KeyCode::Tab,
        KeyCode::Up,
        KeyCode::Down,
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::Backspace,
        KeyCode::PageUp,
        KeyCode::PageDown,
    ];
    let code = match r.below(4) {
        0 => KEYS[r.below(KEYS.len())],
        1 => KeyCode::F(1 + r.below(10) as u8),
        _ => KeyCode::Char((32 + r.below(95)) as u8 as char),
    };
    let mods = if r.below(8) == 0 {
        KeyModifiers::CONTROL
    } else {
        KeyModifiers::NONE
    };
    KeyEvent::new(code, mods)
}

fn draw(app: &mut App, w: u16, h: u16) {
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    t.draw(|f| crate::ui::draw(f, app)).unwrap();
    for c in &t.backend().buffer().content {
        assert!(!c.symbol().chars().any(char::is_control));
    }
}

#[test]
fn random_keys_at_random_sizes_never_panic() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::with_paths(rt.handle().clone(), Paths::under(dir.path())).unwrap();
    // No network, and files written by random input stay in the temporary folder.
    app.config.repositories.clear();
    std::env::set_current_dir(dir.path()).unwrap();
    for s in Screen::ALL {
        app.goto(s);
        for (w, h) in [(1, 1), (2, 3), (10, 5), (40, 10), (80, 24), (300, 100)] {
            draw(&mut app, w, h);
        }
    }
    let mut r = Rng::new(7);
    for i in 0..3000 {
        let k = key(&mut r);
        // Ctrl+key combinations that start a network search or the editor stay out.
        app.on_key(k);
        app.quit = false;
        if i % 7 == 0 {
            app.on_paste(r.text(30));
        }
        if i % 5 == 0 {
            let (w, h) = (1 + r.below(120) as u16, 1 + r.below(40) as u16);
            draw(&mut app, w, h);
        }
        // Periodically return to a known state so that screens keep changing.
        if i % 200 == 0 {
            app.modal = crate::app::Modal::None;
            app.goto(Screen::ALL[r.below(Screen::ALL.len())]);
        }
    }
}
