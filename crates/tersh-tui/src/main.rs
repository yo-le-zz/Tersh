mod admin;
mod app;
mod auth;
mod dash;
mod files;
mod plug;
mod settings;
mod term;
mod ui;
mod ui_more;
mod util;
mod util_more;

use app::App;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event,
};
use ratatui::crossterm::execute;
use std::time::Duration;

fn main() {
    // Built-in plugins run inside this executable: `tersh --plugin <id>`.
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 && args[1] == "--plugin" {
        std::process::exit(tersh_plugins::run(&args[2]));
    }
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("tersh {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("tersh: cannot start async runtime: {e}");
            std::process::exit(1);
        }
    };
    let mut app = match App::new(rt.handle().clone()) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("tersh: {e}");
            std::process::exit(1);
        }
    };

    let mut terminal = ratatui::init();
    if app.config.mouse {
        // Mouse is optional: a terminal without support must not stop the app.
        let _ = execute!(std::io::stdout(), EnableMouseCapture);
    }
    let _ = execute!(std::io::stdout(), EnableBracketedPaste);
    let result = run(&mut terminal, &mut app);
    app.shutdown();
    let _ = execute!(
        std::io::stdout(),
        DisableMouseCapture,
        DisableBracketedPaste
    );
    ratatui::restore();
    if let Err(e) = result {
        eprintln!("tersh: {e}");
        std::process::exit(1);
    }
}

fn run(terminal: &mut ratatui::DefaultTerminal, app: &mut App) -> std::io::Result<()> {
    while !app.quit {
        app.drain_events();
        if let Some((id, remote, local)) = app.pending_edit.take() {
            // Hand the terminal to the editor, then take it back.
            ratatui::restore();
            let result = files::launch_editor(&local);
            *terminal = ratatui::init();
            if app.config.mouse {
                let _ = execute!(std::io::stdout(), EnableMouseCapture);
            }
            let _ = execute!(std::io::stdout(), EnableBracketedPaste);
            app.finish_edit(&id, remote, local, result);
        }
        terminal.draw(|f| ui::draw(f, app))?;
        if event::poll(Duration::from_millis(50))? {
            match event::read()? {
                Event::Key(k) => app.on_key(k),
                Event::Mouse(m) => app.on_mouse(m),
                Event::Paste(t) => app.on_paste(t),
                _ => {}
            }
        }
    }
    Ok(())
}
