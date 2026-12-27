//! SFTP, Admin, Plugins, Themes, Settings views and all modal dialogs.

use crate::app::{App, Modal, Screen};
use crate::ui::{block, rgb, Pal};
use crate::util_more::clip;
use crate::{admin, settings, util};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Borders, Clear, List, ListItem, ListState, Paragraph, Row, Sparkline, Table, TableState,
    Tabs, Wrap,
};
use ratatui::Frame;
use tersh_core::admin::Module;
use tersh_core::keybindings::ACTIONS;
use tersh_core::repo::{Kind, Trust};

fn muted(p: &Pal) -> Style {
    Style::default().fg(p.muted)
}

pub fn sftp_view(f: &mut Frame, app: &App, area: Rect, p: &Pal) {
    let Some(c) = app.active_conn() else {
        f.render_widget(
            Paragraph::new("Select a connected server and press 'o' in the Servers screen.")
                .block(block(" SFTP ", p))
                .style(muted(p)),
            area,
        );
        return;
    };
    let Some(s) = &c.sftp else {
        let msg = if c.sftp_opening {
            "opening SFTP..."
        } else {
            "Press Enter to open SFTP on this server."
        };
        f.render_widget(
            Paragraph::new(msg).block(block(format!(" SFTP — {} ", c.server.name), p)),
            area,
        );
        return;
    };
    let items: Vec<ListItem> = s
        .entries
        .iter()
        .map(|e| {
            let (icon, st) = if e.is_dir {
                ("▸ ", Style::default().fg(p.accent))
            } else {
                ("  ", Style::default())
            };
            let size = if e.is_dir {
                String::new()
            } else {
                util::human_bytes(e.size as f64)
            };
            ListItem::new(Line::from(vec![
                Span::styled(format!("{icon}{:<38}", clip(&e.name, 36)), st),
                Span::styled(format!("{:<11}", e.perms), muted(p)),
                Span::styled(size, muted(p)),
            ]))
        })
        .collect();
    let title = format!(" {}:{} ", c.server.name, s.cwd);
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(2)])
        .split(area);
    let mut state = ListState::default().with_selected(if s.entries.is_empty() {
        None
    } else {
        Some(s.sel)
    });
    f.render_stateful_widget(
        List::new(items)
            .block(block(title, p))
            .highlight_style(Style::default().bg(p.sel)),
        rows[0],
        &mut state,
    );
    f.render_widget(Paragraph::new(vec![
        Line::styled(" Enter open · Bksp up · d download · u upload (or drop a file) · e edit · x delete · n mkdir · m rename", muted(p)),
        Line::styled(" c copy · M move · p chmod · f find · C compare with local folder · a plugin actions · r refresh", muted(p)),
    ]), rows[1]);
}

pub fn admin_view(f: &mut Frame, app: &App, area: Rect, p: &Pal) {
    let Some(c) = app.active_conn() else {
        f.render_widget(
            Paragraph::new("Connect to a server, then press 'm' on it in the Servers screen.")
                .block(block(" Admin ", p))
                .style(muted(p)),
            area,
        );
        return;
    };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(4),
            Constraint::Length(9),
        ])
        .split(area);
    let titles: Vec<Line> = (0..admin::TAB_COUNT)
        .map(|i| Line::from(format!(" {} ", admin::tab_title(i))))
        .collect();
    f.render_widget(
        Tabs::new(titles)
            .select(app.admin.tab)
            .style(muted(p))
            .highlight_style(
                Style::default()
                    .fg(p.accent)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            )
            .divider("|"),
        rows[0],
    );
    let id = c.server.id.clone();
    let name = c.server.name.clone();
    let tab = app.admin.tab;
    let out_title = if app.admin.output_title.is_empty() {
        " Output ".to_string()
    } else {
        format!(" {} ", app.admin.output_title)
    };
    let output: Vec<Line> = app
        .admin
        .output
        .iter()
        .rev()
        .take(7)
        .rev()
        .map(|l| Line::from(clip(l, 200)))
        .collect();

    if tab == admin::TAB_SHELL {
        let parts = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(3), Constraint::Length(3)])
            .split(Rect::new(
                rows[1].x,
                rows[1].y,
                rows[1].width,
                rows[1].height + rows[2].height,
            ));
        let all: Vec<Line> = app
            .admin
            .output
            .iter()
            .map(|l| Line::from(clip(l, 300)))
            .collect();
        let skip = all
            .len()
            .saturating_sub(parts[0].height.saturating_sub(2) as usize);
        f.render_widget(
            Paragraph::new(all.into_iter().skip(skip).collect::<Vec<_>>())
                .block(block(out_title, p)),
            parts[0],
        );
        f.render_widget(Paragraph::new(format!("$ {}_", app.admin.input)).block(block(format!(" {name} — Enter run · Ctrl+G guided · Ctrl+T plugin tools · Up/Down history · PgUp/PgDn tabs "), p)), parts[1]);
        return;
    }
    if tab == admin::TAB_AGENT {
        let text = app
            .admin
            .agent_text
            .get(&id)
            .cloned()
            .unwrap_or_else(|| "checking...".into());
        let mut lines: Vec<Line> = text.lines().map(|l| Line::from(l.to_string())).collect();
        lines.push(Line::from(""));
        lines.push(Line::styled(
            "i upload and install from this machine · d install by download (one command) · D same, discoverable on the LAN · s start · x stop · R restart · u uninstall · r refresh",
            muted(p),
        ));
        lines.push(Line::styled("The agent is optional: it keeps a persistent metrics history. Tersh reaches it through SSH, no extra port.", muted(p)));
        f.render_widget(
            Paragraph::new(lines)
                .wrap(Wrap { trim: false })
                .block(block(format!(" Agent on {name} "), p)),
            Rect::new(rows[1].x, rows[1].y, rows[1].width, rows[1].height),
        );
        f.render_widget(Paragraph::new(output).block(block(out_title, p)), rows[2]);
        return;
    }
    let m = Module::ALL[tab];
    let help = match m {
        Module::Services => "s start · x stop · R restart · e enable · D disable",
        Module::Processes => "K terminate (SIGTERM)",
        Module::Docker => "s start · x stop · R restart · D remove",
        _ => "read-only",
    };
    let title = format!(
        " {} on {name} — {help} · r refresh · / filter{} ",
        m.title(),
        if app.admin.filter.is_empty() {
            String::new()
        } else {
            format!(" ({})", app.admin.filter)
        }
    );
    match &app.admin.table {
        Some((tid, tm, Ok(t))) if tid == &id && *tm == m => {
            let rowsf = app.filtered_rows(t);
            let widths: Vec<Constraint> = t
                .headers
                .iter()
                .enumerate()
                .map(|(i, _)| {
                    if i + 1 == t.headers.len() {
                        Constraint::Min(10)
                    } else {
                        Constraint::Length(if t.headers.len() == 1 { 200 } else { 22 })
                    }
                })
                .collect();
            let body: Vec<Row> = rowsf
                .iter()
                .map(|r| Row::new(r.iter().map(|c| clip(c, 120)).collect::<Vec<_>>()))
                .collect();
            let table = Table::new(body, widths)
                .header(
                    Row::new(t.headers.clone())
                        .style(Style::default().fg(p.accent).add_modifier(Modifier::BOLD)),
                )
                .row_highlight_style(Style::default().bg(p.sel))
                .block(block(title, p));
            let mut st = TableState::default().with_selected(if rowsf.is_empty() {
                None
            } else {
                Some(app.admin.sel)
            });
            f.render_stateful_widget(table, rows[1], &mut st);
        }
        Some((tid, tm, Err(e))) if tid == &id && *tm == m => {
            f.render_widget(
                Paragraph::new(format!("Unavailable: {e}"))
                    .wrap(Wrap { trim: false })
                    .style(Style::default().fg(p.warn))
                    .block(block(title, p)),
                rows[1],
            );
        }
        _ => f.render_widget(
            Paragraph::new("loading...")
                .block(block(title, p))
                .style(muted(p)),
            rows[1],
        ),
    }
    f.render_widget(Paragraph::new(output).block(block(out_title, p)), rows[2]);
}

pub fn plugins_view(f: &mut Frame, app: &App, area: Rect, p: &Pal) {
    if app.plugin_view_catalog {
        return catalog_view(f, app, area, p);
    }
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
        .split(area);
    let list = app.plugin_cache.clone();
    let items: Vec<ListItem> = list
        .iter()
        .map(|pl| {
            let running = app
                .plugin_handles
                .get(&pl.manifest.id)
                .is_some_and(|h| h.is_running());
            let (mark, col) = if running {
                ("● running ", p.ok)
            } else if pl.enabled {
                ("◐ enabled ", p.warn)
            } else if pl.problem.is_some() {
                ("✘ blocked ", p.err)
            } else {
                ("○ disabled", p.muted)
            };
            ListItem::new(Line::from(vec![
                Span::styled(mark.to_string(), Style::default().fg(col)),
                Span::raw(format!(" {} v{}", pl.manifest.name, pl.manifest.version)),
            ]))
        })
        .collect();
    let mut state = ListState::default().with_selected(if list.is_empty() {
        None
    } else {
        Some(app.plugin_sel)
    });
    let title =
        " Plugins — Enter enable/disable · A enable all built-in · x uninstall · c catalog ";
    if list.is_empty() {
        f.render_widget(Paragraph::new("No plugin installed.\nPress 'c' to browse the catalog.\nSee docs/plugins.md to write your own.").block(block(title, p)).style(muted(p)), cols[0]);
    } else {
        f.render_stateful_widget(
            List::new(items)
                .block(block(title, p))
                .highlight_style(Style::default().bg(p.sel)),
            cols[0],
            &mut state,
        );
    }
    let mut lines: Vec<Line> = Vec::new();
    let mut series: Vec<u64> = Vec::new();
    if let Some(pl) = list.get(app.plugin_sel) {
        let m = &pl.manifest;
        lines.push(Line::styled(
            format!("{} v{} — {}", m.name, m.version, m.author),
            Style::default().add_modifier(Modifier::BOLD),
        ));
        lines.push(Line::from(m.description.clone()));
        if !m.usage.is_empty() {
            lines.push(Line::styled(
                "Press u for step-by-step instructions",
                Style::default().fg(p.accent),
            ));
        }
        lines.push(Line::from(format!("plugin API: {}", m.api)));
        if let Some(pr) = &pl.problem {
            lines.push(Line::styled(
                format!("cannot run: {pr}"),
                Style::default().fg(p.err),
            ));
        }
        lines.push(Line::from("permissions:"));
        for perm in &m.permissions {
            let granted = pl.grants.allows(*perm);
            lines.push(Line::styled(
                format!(
                    "  {} {:?}{}",
                    if granted { "✔" } else { "·" },
                    perm,
                    if perm.is_sensitive() {
                        "  (sensitive)"
                    } else {
                        ""
                    }
                ),
                Style::default().fg(if perm.is_sensitive() { p.warn } else { p.fg }),
            ));
        }
        for ((owner, _), (t, text, s)) in &app.plugin_ui.views {
            if owner == &m.id {
                lines.push(Line::from(""));
                lines.push(Line::styled(
                    format!("view: {t}"),
                    Style::default().fg(p.accent),
                ));
                lines.extend(text.lines().take(6).map(|l| Line::from(l.to_string())));
                if !s.is_empty() {
                    series = s.iter().map(|v| v.max(0.0) as u64).collect();
                }
            }
        }
    }
    let parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(4),
            Constraint::Length(if series.is_empty() { 0 } else { 4 }),
        ])
        .split(cols[1]);
    f.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(block(" Details ", p)),
        parts[0],
    );
    if !series.is_empty() {
        f.render_widget(
            Sparkline::default()
                .data(series)
                .style(Style::default().fg(p.accent))
                .block(block(" Visualization ", p)),
            parts[1],
        );
    }
}

pub fn views(f: &mut Frame, app: &App, area: Rect, p: &Pal) {
    let views: Vec<_> = app.plugin_ui.views.iter().collect();
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(30), Constraint::Min(10)])
        .split(area);
    let sel = app.views_sel.min(views.len().saturating_sub(1));
    let names: Vec<Line> = views
        .iter()
        .enumerate()
        .skip(sel.saturating_sub(usize::from(cols[0].height.saturating_sub(3))))
        .map(|(i, ((owner, _), (title, _, _)))| {
            let mark = if i == sel { "> " } else { "  " };
            Line::from(crate::contrib::clean(
                &format!("{mark}{title} ({owner})"),
                80,
            ))
        })
        .collect();
    f.render_widget(
        Paragraph::new(names).block(block(" Plugin views ", p)),
        cols[0],
    );
    let (text, series) = match views.get(sel) {
        Some((_, (_, text, series))) => (
            crate::contrib::clean(text, 20_000),
            series.iter().map(|v| v.max(0.0) as u64).collect(),
        ),
        None => (
            "No plugin has published a view yet.".to_string(),
            Vec::new(),
        ),
    };
    let parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(3),
            Constraint::Length(if series.is_empty() { 0 } else { 6 }),
        ])
        .split(cols[1]);
    f.render_widget(
        Paragraph::new(text)
            .wrap(Wrap { trim: false })
            .block(block(" View ", p)),
        parts[0],
    );
    if !series.is_empty() {
        f.render_widget(
            Sparkline::default()
                .data(series)
                .style(Style::default().fg(p.accent))
                .block(block(" Graph ", p)),
            parts[1],
        );
    }
}

fn catalog_view(f: &mut Frame, app: &App, area: Rect, p: &Pal) {
    let parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(4),
            Constraint::Length(if app.catalog_errors.is_empty() { 0 } else { 3 }),
        ])
        .split(area);
    let title = format!(
        " Catalog{} — Enter preview+install · x uninstall · r refresh · c installed ",
        if app.catalog_loading {
            " (loading...)"
        } else {
            ""
        }
    );
    let items: Vec<ListItem> = app
        .offers
        .iter()
        .map(|o| {
            let trust = match o.trust {
                Trust::Official => Span::styled("official  ", Style::default().fg(p.ok)),
                Trust::Unverified => Span::styled(
                    "UNVERIFIED",
                    Style::default().fg(p.err).add_modifier(Modifier::BOLD),
                ),
            };
            let kind = match o.entry.kind {
                Kind::Theme => "theme ",
                Kind::Plugin => "plugin",
            };
            let state = match (&o.installed_version, o.update_available, o.compatible) {
                (_, _, false) => "incompatible".to_string(),
                (Some(v), true, _) => format!("update {v} -> {}", o.entry.version),
                (Some(v), false, _) => format!("installed {v}"),
                (None, _, _) => format!("v{}", o.entry.version),
            };
            ListItem::new(Line::from(vec![
                trust,
                Span::raw(format!(" {kind} {:<22} {state}  ", clip(&o.entry.name, 22))),
                Span::styled(clip(&o.entry.description, 40), muted(p)),
            ]))
        })
        .collect();
    let mut state = ListState::default().with_selected(if app.offers.is_empty() {
        None
    } else {
        Some(app.offer_sel)
    });
    if app.offers.is_empty() {
        f.render_widget(
            Paragraph::new(if app.catalog_loading {
                "loading catalogs..."
            } else {
                "No entries. Check your repositories in Settings (F8)."
            })
            .block(block(title, p))
            .style(muted(p)),
            parts[0],
        );
    } else {
        f.render_stateful_widget(
            List::new(items)
                .block(block(title, p))
                .highlight_style(Style::default().bg(p.sel)),
            parts[0],
            &mut state,
        );
    }
    if !app.catalog_errors.is_empty() {
        f.render_widget(
            Paragraph::new(
                app.catalog_errors
                    .iter()
                    .map(|e| Line::from(clip(e, 150)))
                    .collect::<Vec<_>>(),
            )
            .style(Style::default().fg(p.warn))
            .block(block(" Repository errors ", p)),
            parts[1],
        );
    }
}

pub fn themes(f: &mut Frame, app: &App, area: Rect, p: &Pal) {
    if app.maker.is_some() {
        return crate::maker::view(f, app, area, p);
    }
    let items: Vec<ListItem> = app
        .themes
        .iter()
        .map(|t| {
            let cur = if t.name == app.config.theme {
                " (current)"
            } else {
                ""
            };
            ListItem::new(Line::from(vec![
                Span::styled("██", Style::default().fg(rgb(&t.colors.accent))),
                Span::styled("██", Style::default().fg(rgb(&t.colors.success))),
                Span::styled("██ ", Style::default().fg(rgb(&t.colors.error))),
                Span::raw(format!("{} v{}{}", t.name, t.version, cur)),
                Span::styled(format!("  by {}", t.author), muted(p)),
            ]))
        })
        .collect();
    let mut state = ListState::default().with_selected(Some(app.theme_sel));
    f.render_stateful_widget(
        List::new(items)
            .block(block(
                " Themes — Enter apply · n NEW (live maker) · m edit · c catalog · i import · e export · x remove ",
                p,
            ))
            .highlight_style(Style::default().bg(p.sel)),
        area,
        &mut state,
    );
}

pub fn settings_view(f: &mut Frame, app: &App, area: Rect, p: &Pal) {
    let rows = settings::rows(app);
    let items: Vec<ListItem> = rows
        .iter()
        .map(|r| ListItem::new(settings::label(app, r)))
        .collect();
    let mut state = ListState::default()
        .with_selected(Some(app.settings_sel.min(rows.len().saturating_sub(1))));
    f.render_stateful_widget(
        List::new(items)
            .block(block(
                " Settings — Enter/Space toggle · ←/→ +/- adjust · x remove ",
                p,
            ))
            .highlight_style(Style::default().bg(p.sel)),
        area,
        &mut state,
    );
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let (w, h) = (w.min(area.width), h.min(area.height));
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    )
}

fn popup(f: &mut Frame, area: Rect, title: &str, lines: Vec<Line>, p: &Pal, color: Color) {
    let r = centered(area, 86, (lines.len() as u16 + 2).max(5));
    f.render_widget(Clear, r);
    f.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .style(Style::default().bg(p.bg).fg(p.fg))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(color))
                    .title(format!(" {title} ")),
            ),
        r,
    );
}

pub fn help_lines(app: &App) -> Vec<Line<'static>> {
    let screen = match app.screen {
        Screen::Servers => "Servers: a add · i import ssh config · Enter connect · s disconnect · t terminal · o sftp · m admin\n  f favorite · r auto-reconnect · d delete · h history · w workspaces · W add/remove in workspace · < > resize",
        Screen::Dashboard => "Dashboard: + / - refresh · n next server · c comparison table. Alerts are set in Settings.",
        Screen::Sftp => "SFTP: Enter open · Bksp up · d download · u upload · e edit · x delete · n mkdir · m rename\n  c copy · M move · p chmod · f find · C compare · X cancel transfers · E last errors\\n  d/u work on folders too · drop a file or folder on the window to upload it",
        Screen::Terminal => "Terminal: every key goes to the remote shell. Shift+PgUp/PgDn scroll, drag with the mouse to copy,\n  paste with your terminal's paste shortcut. F1-F8 leave the terminal.",
        Screen::Admin => "Admin: PgUp/PgDn change module · r refresh · / filter · actions are listed in each module title\n  Shell: Enter run (destructive commands ask first) · Ctrl+G guided commands · Ctrl+T plugin tools",
        Screen::Plugins => "Plugins: Enter enable (choose permissions) / disable · A enable all built-in · x uninstall · r restart · c catalog",
        Screen::Themes => "Themes: Enter apply · c catalog · i import · e export · x remove",
        Screen::Settings => "Settings: everything is configurable here, including key bindings and repositories.",
        Screen::Views => "Views: views published by plugins · ↑/↓ choose a view",
    };
    let screen = app
        .override_text(&format!("help.{}", app.screen.slug()))
        .unwrap_or(screen);
    let mut v: Vec<Line> = screen.lines().map(|l| Line::from(l.to_string())).collect();
    v.push(Line::from(""));
    v.push(Line::from("Global key bindings (change them in Settings):"));
    for (name, def, desc) in ACTIONS {
        let cur = app
            .config
            .keybindings
            .get(*name)
            .cloned()
            .unwrap_or_else(|| def.to_string());
        v.push(Line::from(format!("  {cur:<12} {name:<12} {desc}")));
    }
    v.push(Line::from(
        "  F1..F8       switch screens (also inside the terminal)",
    ));
    v.push(Line::from(""));
    v.push(Line::from("Documentation: press Ctrl+P and type 'docs' for a guide on every feature. Press any key to close."));
    v
}

pub fn modal(f: &mut Frame, app: &App, area: Rect, p: &Pal) {
    match &app.modal {
        Modal::None => {}
        Modal::Info(t) => popup(
            f,
            area,
            "Tersh",
            t.lines().map(|l| Line::from(l.to_string())).collect(),
            p,
            p.accent,
        ),
        Modal::Help => popup(f, area, "Help", help_lines(app), p, p.accent),
        Modal::Text {
            title,
            lines,
            scroll,
        } => {
            let h = area.height.saturating_sub(6).max(5) as usize;
            let shown: Vec<Line> = lines
                .iter()
                .skip(*scroll)
                .take(h)
                .map(|l| Line::from(clip(l, 120)))
                .collect();
            let mut v = shown;
            v.push(Line::styled("↑/↓ scroll · any other key closes", muted(p)));
            popup(f, area, title, v, p, p.accent);
        }
        Modal::Form(form) => {
            let masked_cred = form
                .values
                .get(4)
                .is_some_and(|a| a.trim().eq_ignore_ascii_case("password"));
            let mut lines: Vec<Line> = form
                .labels
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    let secret = (i == 5 && masked_cred) || i == 6;
                    let v = if secret {
                        "•".repeat(form.values[i].chars().count())
                    } else {
                        form.values[i].clone()
                    };
                    let cur = if i == form.idx { "_" } else { "" };
                    let st = if i == form.idx {
                        Style::default().fg(p.accent)
                    } else {
                        Style::default()
                    };
                    Line::styled(format!("{l:<30} {v}{cur}"), st)
                })
                .collect();
            lines.push(Line::from(""));
            lines.push(Line::styled(
                "Tab/Enter next · Enter on last field saves · Esc cancels",
                muted(p),
            ));
            popup(f, area, "Add server", lines, p, p.accent);
        }
        Modal::Passphrase { create, input, .. } => {
            let t = if *create {
                "Create the vault: choose a passphrase (8+ characters)"
            } else {
                "Unlock the vault"
            };
            popup(
                f,
                area,
                "Vault",
                vec![
                    Line::from(t),
                    Line::from(format!("> {}_", "•".repeat(input.chars().count()))),
                    Line::styled("Enter validates · Esc cancels", muted(p)),
                ],
                p,
                p.accent,
            );
        }
        Modal::Confirm { text, .. } => {
            let mut l: Vec<Line> = text.lines().map(|x| Line::from(x.to_string())).collect();
            l.push(Line::styled("y = yes · any other key = no", muted(p)));
            popup(f, area, "Confirm", l, p, p.warn);
        }
        Modal::Replay => {
            if let Some(r) = &app.replay {
                let screen = r.parser.screen();
                let lines: Vec<Line> = screen
                    .rows(0, screen.size().1)
                    .take(usize::from(area.height.saturating_sub(4)))
                    .map(Line::from)
                    .collect();
                let state = if r.next >= r.cast.events.len() {
                    "finished · Esc closes"
                } else {
                    "playing · Esc closes"
                };
                popup(f, area, state, lines, p, p.accent);
            }
        }
        Modal::Prompt { title, input, kind } => {
            let shown = if matches!(kind, crate::app::PromptKind::PluginAsk(true))
                || matches!(kind, crate::app::PromptKind::Tool(t) if t.secret())
            {
                "•".repeat(input.chars().count())
            } else {
                input.clone()
            };
            popup(
                f,
                area,
                title,
                vec![
                    Line::from(format!("> {shown}_")),
                    Line::styled("Enter validates · Esc cancels", muted(p)),
                ],
                p,
                p.accent,
            )
        }
        Modal::Devices {
            devices,
            sel,
            scanning,
        } => {
            let mut l = vec![Line::styled(
                if *scanning {
                    "Scanning the network..."
                } else {
                    "Machines running a discoverable Tersh agent"
                },
                Style::default().add_modifier(Modifier::BOLD),
            )];
            if !*scanning && devices.is_empty() {
                l.push(Line::styled("None found. The agent must run with --discoverable (see the Agent tab, key D). Broadcast may not cross subnets: press s to scan a network.", Style::default().fg(p.warn)));
            }
            for (i, d) in devices.iter().enumerate() {
                let added = if app.already_added(d) {
                    "  (already added)"
                } else {
                    ""
                };
                let fp = if d.info.hostkey.is_empty() {
                    "no host key".to_string()
                } else {
                    clip(&d.info.hostkey, 22)
                };
                l.push(
                    Line::from(format!(
                        "{} {:<18} {:<15} ssh:{:<5} {} · agent {} · {}{added}",
                        if i == *sel { "▶" } else { " " },
                        clip(&d.info.name, 18),
                        d.addr,
                        d.info.ssh_port,
                        clip(&d.info.os, 22),
                        d.info.agent,
                        fp
                    ))
                    .style(if i == *sel {
                        Style::default().bg(p.sel)
                    } else {
                        Style::default()
                    }),
                );
            }
            l.push(Line::from(""));
            l.push(Line::styled("Enter add this machine (authentication wizard) · A add all · r rescan · s scan a network · Esc close", muted(p)));
            l.push(Line::styled("Discovery is not authenticated: you will compare the SSH fingerprint at first connection.", muted(p)));
            popup(f, area, "Discover devices", l, p, p.accent);
        }
        Modal::HostKey {
            host,
            port,
            algo,
            fingerprint,
            stored,
        } => {
            let mut l = vec![
                Line::from(format!("Host: {host}:{port}")),
                Line::from(format!("Key type: {algo}")),
                Line::from(format!("Fingerprint: {fingerprint}")),
                Line::from(""),
            ];
            if let Some(announced) = app.announced.get(&(host.clone(), *port)) {
                if announced == fingerprint {
                    l.push(Line::styled(
                        "✔ matches the fingerprint announced by the Tersh agent on this machine",
                        Style::default().fg(p.ok),
                    ));
                } else {
                    l.push(Line::styled(format!("✘ DOES NOT MATCH the announced fingerprint ({announced}): do not trust this connection"), Style::default().fg(p.err).add_modifier(Modifier::BOLD)));
                }
            }
            let color = if let Some(s) = stored {
                l.push(Line::styled(
                    "WARNING: THE HOST KEY HAS CHANGED.",
                    Style::default().fg(p.err).add_modifier(Modifier::BOLD),
                ));
                l.push(Line::from(format!("Stored fingerprint: {s}")));
                l.push(Line::from(
                    "This can mean a reinstall — or someone intercepting the connection.",
                ));
                l.push(Line::from(
                    "Verify out of band. Press R (capital) to replace the key, Esc to cancel.",
                ));
                p.err
            } else {
                l.push(Line::from(
                    "First connection to this host. Compare the fingerprint with the server's.",
                ));
                l.push(Line::from("y = trust and connect · Esc = cancel"));
                p.warn
            };
            popup(f, area, "Host key verification", l, p, color);
        }
        Modal::Palette { input, sel } => {
            let items = settings::palette_items(app, input);
            let mut l = vec![Line::styled(
                format!("> {input}_"),
                Style::default().fg(p.accent),
            )];
            for (i, (label, _)) in items.iter().enumerate() {
                l.push(Line::styled(
                    format!("{} {label}", if i == *sel { "▶" } else { " " }),
                    if i == *sel {
                        Style::default().bg(p.sel)
                    } else {
                        Style::default()
                    },
                ));
            }
            if items.is_empty() {
                l.push(Line::styled("no match", muted(p)));
            }
            popup(f, area, "Command palette", l, p, p.accent);
        }
        Modal::Choose { title, items, sel } => {
            let mut l: Vec<Line> = items
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    Line::styled(
                        format!("{} {s}", if i == *sel { "▶" } else { " " }),
                        if i == *sel {
                            Style::default().bg(p.sel)
                        } else {
                            Style::default()
                        },
                    )
                })
                .collect();
            l.push(Line::styled("↑/↓ · Enter select · Esc cancel", muted(p)));
            popup(f, area, title, l, p, p.accent);
        }
        Modal::PluginPerms { id, perms, sel } => {
            let mut l = vec![Line::from(format!(
                "Choose the permissions to grant to '{id}'. Sensitive ones are off by default."
            ))];
            for (i, (perm, on)) in perms.iter().enumerate() {
                let sens = if perm.is_sensitive() {
                    "  (SENSITIVE)"
                } else {
                    ""
                };
                l.push(Line::styled(
                    format!(
                        "{} [{}] {:?}{sens}",
                        if i == *sel { "▶" } else { " " },
                        if *on { "x" } else { " " },
                        perm
                    ),
                    if perm.is_sensitive() {
                        Style::default().fg(p.warn)
                    } else {
                        Style::default()
                    },
                ));
            }
            l.push(Line::styled(
                "Space toggle · Enter enable the plugin · Esc cancel",
                muted(p),
            ));
            popup(f, area, "Plugin permissions", l, p, p.warn);
        }
        Modal::AuthChoice { draft, sel } => {
            let mut l = vec![
                Line::styled(
                    format!("How should Tersh prove who you are to {}?", draft.host),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
                Line::from(""),
            ];
            for (i, (name, level, text)) in crate::auth::CHOICES.iter().enumerate() {
                let on = i == *sel;
                let head = format!("{} {}  {name}", if on { "▶" } else { " " }, i + 1);
                l.push(Line::styled(
                    head,
                    if on {
                        Style::default().bg(p.sel).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default()
                    },
                ));
                let col = if i == 2 {
                    p.err
                } else if i == 1 {
                    p.warn
                } else {
                    p.ok
                };
                l.push(Line::from(vec![
                    Span::raw("     security: "),
                    Span::styled(
                        level.to_string(),
                        Style::default().fg(col).add_modifier(Modifier::BOLD),
                    ),
                ]));
                l.push(Line::styled(format!("     {text}"), muted(p)));
                if i == 0 {
                    let (t, c) = if crate::auth::agent_available() {
                        ("     ✔ an SSH agent was detected on this machine", p.ok)
                    } else {
                        ("     ✘ no SSH agent detected right now", p.warn)
                    };
                    l.push(Line::styled(t, Style::default().fg(c)));
                }
                l.push(Line::from(""));
            }
            l.push(Line::styled("Not to be confused with the optional Tersh remote agent (Admin > Tersh agent), which only records metrics.", muted(p)));
            l.push(Line::styled(
                "↑/↓ or 1-3 choose · Enter continue · Esc cancel",
                muted(p),
            ));
            popup(f, area, "Authentication method", l, p, p.accent);
        }
        Modal::KeyPicker { dir, keys, sel, .. } => {
            let mut l = vec![
                Line::styled(
                    format!("Private keys found in {dir}"),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
                Line::from(""),
            ];
            if keys.is_empty() {
                l.push(Line::styled("No private key found here. Press f to scan another folder or m to type a path.", Style::default().fg(p.warn)));
            }
            for (i, k) in keys.iter().enumerate() {
                let (enc, col) = match k.encrypted {
                    tersh_core::keyscan::Encrypted::Yes => ("passphrase: yes", p.ok),
                    tersh_core::keyscan::Encrypted::No => ("passphrase: NO", p.warn),
                    tersh_core::keyscan::Encrypted::Unknown => ("passphrase: unknown", p.muted),
                };
                let mut st = vec![
                    Span::raw(format!(
                        "{} {:<22} {:<14} ",
                        if i == *sel { "▶" } else { " " },
                        clip(&k.name, 22),
                        clip(&k.algo, 14)
                    )),
                    Span::styled(format!("{enc:<20}"), Style::default().fg(col)),
                ];
                st.push(Span::raw(format!(
                    "{}{}",
                    if k.has_pub { " .pub" } else { "" },
                    if k.cert.is_some() {
                        " +certificate"
                    } else {
                        ""
                    }
                )));
                if k.loose_permissions {
                    st.push(Span::styled(
                        "  ⚠ file readable by others (chmod 600)",
                        Style::default().fg(p.warn),
                    ));
                }
                l.push(Line::from(st).style(if i == *sel {
                    Style::default().bg(p.sel)
                } else {
                    Style::default()
                }));
            }
            l.push(Line::from(""));
            l.push(Line::styled(
                "↑/↓ choose · Enter use this key · f another folder · m type a path · Esc back",
                muted(p),
            ));
            popup(f, area, "Choose a private key", l, p, p.accent);
        }
        Modal::Secret { title, input, .. } => {
            popup(
                f,
                area,
                "Secret",
                vec![
                    Line::from(title.clone()),
                    Line::from(format!("> {}_", "•".repeat(input.chars().count()))),
                    Line::styled("Enter validates · Esc cancels", muted(p)),
                ],
                p,
                p.accent,
            );
        }
        Modal::InstallPreview { offer, preview } => {
            let o = app.offers.get(*offer);
            let unverified = o.is_some_and(|o| o.trust != Trust::Official);
            let mut l = vec![Line::styled(
                preview.description.clone(),
                Style::default().add_modifier(Modifier::BOLD),
            )];
            if unverified {
                l.push(Line::styled(
                    tersh_core::repo::UNVERIFIED_WARNING,
                    Style::default().fg(p.err).add_modifier(Modifier::BOLD),
                ));
            }
            if let Some(o) = o {
                l.push(Line::from(format!(
                    "source: {}   version: {}   sha256 verified",
                    o.source, o.entry.version
                )));
                if !o.entry.source_url.is_empty() {
                    l.push(Line::from(format!("source code: {}", o.entry.source_url)));
                }
            }
            l.extend(
                preview
                    .details
                    .iter()
                    .take(14)
                    .map(|d| Line::from(clip(d, 100))),
            );
            l.push(Line::styled(
                if unverified {
                    "Press capital Y to install anyway · Esc cancels"
                } else {
                    "y = install · Esc cancels"
                },
                muted(p),
            ));
            popup(
                f,
                area,
                "Install",
                l,
                p,
                if unverified { p.err } else { p.accent },
            );
        }
    }
}

/// Detailed view available with the Tersh agent: cores, processes, disks, network, sensors.
pub fn ext_detail(f: &mut Frame, c: &crate::app::Conn, area: Rect, p: &Pal) {
    let Some(e) = &c.agent_ext else { return };
    let title = format!(
        " {} — agent details · {} processes{} · x back ",
        c.server.name,
        e.procs_total,
        e.containers
            .map(|n| format!(" · {n} containers"))
            .unwrap_or_default()
    );
    let b = block(title, p);
    let inner = b.inner(area);
    f.render_widget(b, area);
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
        .split(inner);

    let mut left: Vec<Line> = vec![Line::styled(
        "CPU cores",
        Style::default().fg(p.accent).add_modifier(Modifier::BOLD),
    )];
    for (i, v) in e.cores.iter().enumerate().take(24) {
        let mut spans = vec![Span::raw(format!("{i:>2} "))];
        spans.extend(crate::ui::bar(Some(*v), 20, p).spans);
        left.push(Line::from(spans));
    }
    let mb = |kb: u64| util::human_bytes(kb as f64 * 1024.0);
    left.push(Line::from(""));
    left.push(Line::from(format!(
        "memory   {} used of {} (cache {})",
        mb(e.mem_used_kb),
        mb(e.mem_total_kb),
        mb(e.mem_cached_kb)
    )));
    if e.swap_total_kb > 0 {
        left.push(Line::from(format!(
            "swap     {} of {}",
            mb(e.swap_used_kb),
            mb(e.swap_total_kb)
        )));
    }
    if let Some(g) = &e.gpu {
        left.push(Line::from(format!(
            "gpu      {:.0}% · {:.0}/{:.0} MB{}",
            g.util_pct,
            g.mem_used_mb,
            g.mem_total_mb,
            g.temp_c
                .map(|t| format!(" · {t:.0} °C"))
                .unwrap_or_default()
        )));
    }
    for (name, t) in e.temps.iter().take(4) {
        left.push(Line::from(format!("temp     {name}: {t:.0} °C")));
    }
    f.render_widget(Paragraph::new(left), cols[0]);

    let mut right: Vec<Line> = vec![Line::styled(
        format!("{:>7} {:<22} {:>6} {:>6}", "PID", "Process", "CPU%", "MEM%"),
        Style::default().fg(p.accent).add_modifier(Modifier::BOLD),
    )];
    for pr in &e.procs {
        right.push(Line::from(format!(
            "{:>7} {:<22} {:>6.1} {:>6.1}",
            pr.pid,
            clip(&pr.name, 22),
            pr.cpu_pct,
            pr.mem_pct
        )));
    }
    right.push(Line::from(""));
    right.push(Line::styled(
        "Disks",
        Style::default().fg(p.accent).add_modifier(Modifier::BOLD),
    ));
    for d in e.disks.iter().take(6) {
        let mut spans = vec![Span::raw(format!("{:<14} ", clip(&d.mount, 14)))];
        spans.extend(crate::ui::bar(Some(d.used_pct), 12, p).spans);
        spans.push(Span::raw(format!("  {}", mb(d.total_kb))));
        right.push(Line::from(spans));
    }
    right.push(Line::from(""));
    right.push(Line::styled(
        "Network interfaces",
        Style::default().fg(p.accent).add_modifier(Modifier::BOLD),
    ));
    for n in e.nets.iter().take(5) {
        right.push(Line::from(format!(
            "{:<12} ↓ {:>10}/s  ↑ {:>10}/s",
            clip(&n.iface, 12),
            util::human_bytes(n.rx_s),
            util::human_bytes(n.tx_s)
        )));
    }
    f.render_widget(Paragraph::new(right), cols[1]);
}
