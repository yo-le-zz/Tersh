mod admin;
mod app;
mod auth;
mod cli;
mod contrib;
mod dash;
mod discover;
mod docs;
mod features;
mod files;
#[cfg(test)]
mod fuzz_ui;
mod maker;
mod plug;
mod plugapi;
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
    if args.len() == 2 && (args[1] == "--help" || args[1] == "-h") {
        cli::help();
        return;
    }
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("tersh {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(2)
                .clamp(2, 4),
        )
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("tersh: cannot start async runtime: {e}");
            std::process::exit(1);
        }
    };
    if args.get(1).is_some_and(|a| a == "plugin") {
        if let Err(e) = cli::plugin(&args[2..], rt.handle()) {
            eprintln!("tersh: {e}");
            std::process::exit(1);
        }
        return;
    }
    let created = match args.get(1..).unwrap_or_default() {
        [] => App::new(rt.handle().clone()),
        [flag, name] if flag == "--profile" => {
            cli::profile(name).and_then(|p| App::with_paths(rt.handle().clone(), p))
        }
        _ => {
            cli::help();
            return;
        }
    };
    let mut app = match created {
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
    tersh_ssh::sftp::set_rate_limit(app.config.rate_limit_kib.saturating_mul(1024));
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
    let mut last_draw = std::time::Instant::now();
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
        // Redraw only when something changed (input, event, edit) or twice a second
        // for clocks and expiring notices: an idle Tersh uses almost no CPU.
        if app.dirty || last_draw.elapsed() >= Duration::from_millis(500) {
            terminal.draw(|f| ui::draw(f, app))?;
            app.dirty = false;
            last_draw = std::time::Instant::now();
        }
        if event::poll(Duration::from_millis(50))? {
            match event::read()? {
                Event::Key(k) => app.on_key(k),
                Event::Mouse(m) => app.on_mouse(m),
                Event::Paste(t) => app.on_paste(t),
                Event::Resize(..) => app.dirty = true,
                _ => {}
            }
        }
    }
    Ok(())
}
