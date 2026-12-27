//! Rendering. Every metric that the server could not provide is shown as
//! "n/a" rather than a made-up value.

use crate::app::{App, Conn, Screen};
use crate::util_more::clip;
use crate::{term, ui_more, util};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Axis, Block, Borders, Cell, Chart, Dataset, Gauge, GraphType, List, ListItem, ListState,
    Paragraph, Row, Table, Tabs,
};
use ratatui::Frame;
use std::time::Duration;
use tersh_core::theme::{parse_hex, Theme};

pub struct Pal {
    pub bg: Color,
    pub fg: Color,
    pub accent: Color,
    pub muted: Color,
    pub ok: Color,
    pub warn: Color,
    pub err: Color,
    pub border: Color,
    pub sel: Color,
}

pub fn rgb(s: &str) -> Color {
    parse_hex(s)
        .map(|(r, g, b)| Color::Rgb(r, g, b))
        .unwrap_or(Color::Reset)
}

pub fn pal(t: &Theme) -> Pal {
    let c = &t.colors;
    Pal {
        bg: rgb(&c.background),
        fg: rgb(&c.foreground),
        accent: rgb(&c.accent),
        muted: rgb(&c.muted),
        ok: rgb(&c.success),
        warn: rgb(&c.warning),
        err: rgb(&c.error),
        border: rgb(&c.border),
        sel: rgb(&c.selection),
    }
}

pub fn block<'a>(title: impl Into<Line<'a>>, p: &Pal) -> Block<'a> {
    Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(p.border))
        .title(title)
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let p = pal(&app.current_theme());
    let area = f.area();
    f.render_widget(
        Block::default().style(Style::default().bg(p.bg).fg(p.fg)),
        area,
    );
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(3),
            Constraint::Length(1),
        ])
        .split(area);

    let titles: Vec<Line> = Screen::ALL
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let slot = format!("tab.{}", s.slug());
            let title = app.override_text(&slot).unwrap_or(s.title());
            Line::from(format!(" F{} {title} ", i + 1))
        })
        .collect();
    let idx = Screen::ALL
        .iter()
        .position(|s| *s == app.screen)
        .unwrap_or(0);
    f.render_widget(
        Tabs::new(titles.clone())
            .select(idx)
            .style(Style::default().fg(p.muted))
            .highlight_style(
                Style::default()
                    .fg(p.accent)
                    .add_modifier(Modifier::BOLD | Modifier::REVERSED),
            )
            .divider(""),
        rows[0],
    );
    app.tab_hits.clear();
    let mut x = rows[0].x;
    for (i, t) in titles.iter().enumerate() {
        let w = t.width() as u16;
        app.tab_hits
            .push((Rect::new(x, rows[0].y, w, 1), Screen::ALL[i]));
        x += w;
    }

    // Plugin panels take a few lines at the bottom of their screen.
    let slug = app.screen.slug();
    let panels: Vec<Line> = app
        .plugin_ui
        .panels
        .iter()
        .filter(|(_, v)| v.2 == slug)
        .take(3)
        .map(|((pl, _), (t, text, _))| {
            let first = text.lines().next().unwrap_or("");
            Line::styled(
                format!("[{pl}] {t}: {first}"),
                Style::default().fg(p.accent),
            )
        })
        .collect();
    let split = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(panels.len() as u16)])
        .split(rows[1]);
    let body = split[0];
    f.render_widget(Paragraph::new(panels), split[1]);

    match app.screen {
        Screen::Servers => servers(f, app, body, &p),
        Screen::Dashboard => dashboard(f, app, body, &p),
        Screen::Sftp => ui_more::sftp_view(f, app, body, &p),
        Screen::Terminal => terminal(f, app, body, &p),
        Screen::Admin => ui_more::admin_view(f, app, body, &p),
        Screen::Plugins => ui_more::plugins_view(f, app, body, &p),
        Screen::Themes => ui_more::themes(f, app, body, &p),
        Screen::Settings => ui_more::settings_view(f, app, body, &p),
        Screen::Views => ui_more::views(f, app, body, &p),
    }
    if let Some(title) = app.override_text(&format!("title.{slug}")) {
        let width = (title.chars().count() as u16 + 2).min(body.width.saturating_sub(4));
        let area = Rect::new(body.x.saturating_add(2), body.y, width, body.height.min(1));
        let style = Style::default().fg(p.accent);
        f.render_widget(Paragraph::new(format!(" {title} ")).style(style), area);
    }
    status(f, app, rows[2], &p);
    ui_more::modal(f, app, area, &p);
    scrub(f.buffer_mut());
}

/// Last line of defence: whatever its origin (file names, command output,
/// plugin text, banners), no control character reaches the real terminal.
fn scrub(buf: &mut ratatui::buffer::Buffer) {
    for cell in &mut buf.content {
        if cell.symbol().chars().any(char::is_control) {
            cell.set_symbol(" ");
        }
    }
}

fn status(f: &mut Frame, app: &App, area: Rect, p: &Pal) {
    let line = if let Some((label, (d, t))) = app.transfers.iter().next() {
        let pct = if *t > 0 { d * 100 / t } else { 0 };
        let more = if app.transfers.len() > 1 {
            format!("  (+{} more)", app.transfers.len() - 1)
        } else {
            String::new()
        };
        let note = app
            .transfer_notes
            .get(label)
            .map(|n| format!(" · {n}"))
            .unwrap_or_default();
        Line::styled(
            format!(
                " {}: {}% ({} / {}){more}{note}",
                clip(label, 40),
                pct.min(100),
                util::human_bytes(*d as f64),
                util::human_bytes(*t as f64)
            ),
            Style::default().fg(p.accent),
        )
    } else if app.searching {
        Line::styled(
            format!(" search: {}_", app.search),
            Style::default().fg(p.accent),
        )
    } else if let Some(n) = app.notices.last().filter(|n| {
        n.at.elapsed() < Duration::from_secs(8) && (app.config.notifications || n.error)
    }) {
        Line::styled(
            format!(" {}", n.text),
            Style::default().fg(if n.error { p.err } else { p.ok }),
        )
    } else {
        let ws = app
            .config
            .active_workspace
            .as_ref()
            .map(|w| format!("[{w}] "))
            .unwrap_or_default();
        let slug = app.screen.slug();
        let hint = app
            .override_text(&format!("hint.{slug}"))
            .or_else(|| app.override_text("hint"))
            .unwrap_or("? help   Ctrl+P palette   q quit");
        let mut extra: Vec<String> = app.plugin_ui.status.values().cloned().collect();
        extra.extend(
            app.plugin_ui
                .actions
                .iter()
                .filter(|a| a.is_in("statusbar"))
                .map(|a| match app.action_key(a) {
                    Some(k) => format!("{k}: {}", a.title),
                    None => format!("F10: {}", a.title),
                }),
        );
        let extra: String = extra.iter().map(|e| format!("  |  {e}")).collect();
        Line::styled(format!(" {ws}{hint}{extra}"), Style::default().fg(p.muted))
    };
    f.render_widget(Paragraph::new(line), area);
}

fn servers(f: &mut Frame, app: &mut App, area: Rect, p: &Pal) {
    let list = app.visible();
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(app.config.list_split_pct),
            Constraint::Min(10),
        ])
        .split(area);
    app.list_area = area;
    app.split_x = cols[1].x;
    let items: Vec<ListItem> = list
        .iter()
        .map(|s| {
            let on = app.conns.contains_key(&s.id);
            let dot = if on {
                Span::styled("● ", Style::default().fg(p.ok))
            } else {
                Span::styled("○ ", Style::default().fg(p.muted))
            };
            let star = if s.favorite { "★ " } else { "  " };
            ListItem::new(Line::from(vec![
                dot,
                Span::raw(star),
                Span::styled(
                    s.name.clone(),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!("  {}", s.address()), Style::default().fg(p.muted)),
                Span::styled(
                    s.group
                        .as_ref()
                        .map(|g| format!("  [{g}]"))
                        .unwrap_or_default(),
                    Style::default().fg(p.accent),
                ),
            ]))
        })
        .collect();
    let ws = app
        .config
        .active_workspace
        .as_ref()
        .map(|w| format!(" · workspace {w}"))
        .unwrap_or_default();
    let title = format!(
        " Servers ({}){ws} — a add · Enter connect · s DISCONNECT · / search · ? help ",
        list.len()
    );
    let mut state =
        ListState::default().with_selected(if list.is_empty() { None } else { Some(app.sel) });
    if list.is_empty() {
        f.render_widget(
            Paragraph::new(
                "No server here.\nPress 'a' to add one, or 'i' to import ~/.ssh/config.",
            )
            .block(block(title, p))
            .style(Style::default().fg(p.muted)),
            cols[0],
        );
    } else {
        f.render_stateful_widget(
            List::new(items)
                .block(block(title, p))
                .highlight_style(Style::default().bg(p.sel)),
            cols[0],
            &mut state,
        );
    }
    // Detail pane (width adjustable with < > or by dragging the border).
    let mut lines: Vec<Line> = Vec::new();
    if let Some(s) = list.get(app.sel) {
        let auth = match &s.auth {
            tersh_core::model::Auth::Agent => "SSH agent (high security)",
            tersh_core::model::Auth::Key { .. } => "private key file (high with a passphrase)",
            tersh_core::model::Auth::Password { .. } => "password in vault (lowest security)",
            tersh_core::model::Auth::Certificate { .. } => "certificate + key (high)",
        };
        let kv = |k: &str, v: String| {
            Line::from(vec![
                Span::styled(format!("{k:<14}"), Style::default().fg(p.muted)),
                Span::raw(v),
            ])
        };
        lines.push(kv("name", s.name.clone()));
        lines.push(kv("address", s.address()));
        lines.push(kv("auth", auth.into()));
        lines.push(kv("group", s.group.clone().unwrap_or_else(|| "-".into())));
        lines.push(kv("refresh", format!("{}s", s.refresh_secs)));
        lines.push(kv(
            "auto-reconnect",
            if s.auto_reconnect {
                "on (r to toggle)".into()
            } else {
                "off (r to toggle)".into()
            },
        ));
        lines.push(kv(
            "status",
            if app.conns.contains_key(&s.id) {
                "connected".into()
            } else {
                "disconnected".into()
            },
        ));
        lines.push(kv(
            "last success",
            app.conn_history
                .last_ok(&s.id)
                .map(crate::util_more::fmt_time)
                .unwrap_or_else(|| "never".into()),
        ));
        lines.push(Line::from(""));
        lines.push(Line::styled(
            "Enter connect · s DISCONNECT · t terminal · o sftp · m admin",
            Style::default().fg(p.muted),
        ));
        lines.push(Line::styled(
            "f favorite · d delete · h history · w workspaces",
            Style::default().fg(p.muted),
        ));
        lines.push(Line::styled(
            "< > resize this pane",
            Style::default().fg(p.muted),
        ));
    }
    f.render_widget(Paragraph::new(lines).block(block(" Details ", p)), cols[1]);
}

fn na() -> String {
    "n/a (unavailable on this server)".into()
}

fn gauge(f: &mut Frame, label: &str, v: Option<f64>, area: Rect, p: &Pal) {
    match v {
        Some(v) => {
            let color = if v >= 90.0 {
                p.err
            } else if v >= 70.0 {
                p.warn
            } else {
                p.ok
            };
            f.render_widget(
                Gauge::default()
                    .ratio((v / 100.0).clamp(0.0, 1.0))
                    .gauge_style(Style::default().fg(color).bg(p.border))
                    .label(format!("{label} {v:.0}%")),
                area,
            );
        }
        None => f.render_widget(
            Paragraph::new(format!("{label}: {}", na())).style(Style::default().fg(p.muted)),
            area,
        ),
    }
}

fn level(v: f64, p: &Pal) -> Color {
    if v >= 90.0 {
        p.err
    } else if v >= 70.0 {
        p.warn
    } else {
        p.ok
    }
}

/// Text bar such as `██████░░░░  62%`; "n/a" when the metric is unavailable.
pub fn bar(v: Option<f64>, width: usize, p: &Pal) -> Line<'static> {
    match v {
        None => Line::styled("n/a", Style::default().fg(p.muted)),
        Some(v) => {
            let v = v.clamp(0.0, 100.0);
            let filled = ((v / 100.0) * width as f64).round() as usize;
            Line::from(vec![
                Span::styled("█".repeat(filled), Style::default().fg(level(v, p))),
                Span::styled("░".repeat(width - filled), Style::default().fg(p.border)),
                Span::raw(format!(" {v:>3.0}%")),
            ])
        }
    }
}

fn rate(v: Option<f64>) -> String {
    v.map(|x| format!("{}/s", util::human_bytes(x)))
        .unwrap_or_else(|| "n/a".into())
}

fn overview(f: &mut Frame, app: &App, conns: &[&Conn], area: Rect, p: &Pal) {
    let header = Row::new(
        [
            "",
            "Server",
            "CPU",
            "RAM",
            "Disk /",
            "Load",
            "Network ↓ / ↑",
            "Uptime",
        ]
        .map(Cell::from),
    )
    .style(Style::default().fg(p.accent).add_modifier(Modifier::BOLD));
    let rows: Vec<Row> = conns
        .iter()
        .map(|c| {
            let alert = app.alerting.iter().any(|(i, _)| i == &c.server.id);
            let (mark, col) = if c.live.error.is_some() {
                ("✘", p.err)
            } else if alert {
                ("⚠", p.warn)
            } else {
                ("●", p.ok)
            };
            let s = c.live.snap.as_ref();
            let active = app.active.as_deref() == Some(&c.server.id);
            let row = Row::new(vec![
                Cell::from(Span::styled(mark, Style::default().fg(col))),
                Cell::from(c.server.name.clone()),
                Cell::from(bar(c.live.derived.cpu_pct, 12, p)),
                Cell::from(bar(c.live.derived.mem_used_pct, 12, p)),
                Cell::from(bar(s.and_then(|s| s.disk_used_pct).map(f64::from), 8, p)),
                Cell::from(
                    s.and_then(|s| s.load)
                        .map(|l| format!("{:.2}", l.0))
                        .unwrap_or_else(|| "n/a".into()),
                ),
                Cell::from(format!(
                    "{} / {}",
                    rate(c.live.derived.net_rx_per_s),
                    rate(c.live.derived.net_tx_per_s)
                )),
                Cell::from(
                    s.and_then(|s| s.uptime_secs)
                        .map(util::human_duration)
                        .unwrap_or_else(|| "n/a".into()),
                ),
            ]);
            if active {
                row.style(Style::default().bg(p.sel))
            } else {
                row
            }
        })
        .collect();
    let widths = [
        Constraint::Length(2),
        Constraint::Length(18),
        Constraint::Length(19),
        Constraint::Length(19),
        Constraint::Length(15),
        Constraint::Length(6),
        Constraint::Length(26),
        Constraint::Min(8),
    ];
    f.render_widget(
        Table::new(rows, widths)
            .header(header)
            .block(block(" Overview — ↑/↓ choose a server ", p)),
        area,
    );
}

fn series(data: &std::collections::VecDeque<f64>) -> Vec<(f64, f64)> {
    data.iter()
        .enumerate()
        .map(|(i, v)| (i as f64, *v))
        .collect()
}

type ChartSet<'a> = (&'a str, Color, Vec<(f64, f64)>);

fn line_chart(
    f: &mut Frame,
    title: String,
    sets: Vec<ChartSet>,
    ymax: f64,
    fmt: fn(f64) -> String,
    area: Rect,
    p: &Pal,
) {
    if sets.iter().all(|(_, _, d)| d.is_empty()) {
        f.render_widget(
            Paragraph::new("collecting samples... (n/a if the server cannot provide this metric)")
                .style(Style::default().fg(p.muted))
                .block(block(title, p)),
            area,
        );
        return;
    }
    let len = sets
        .iter()
        .map(|(_, _, d)| d.len())
        .max()
        .unwrap_or(2)
        .max(2);
    let datasets: Vec<Dataset> = sets
        .iter()
        .map(|(name, color, data)| {
            Dataset::default()
                .name(*name)
                .marker(Marker::Braille)
                .graph_type(GraphType::Line)
                .style(Style::default().fg(*color))
                .data(data)
        })
        .collect();
    let chart = Chart::new(datasets)
        .block(block(title, p))
        .x_axis(
            Axis::default()
                .bounds([0.0, (len - 1) as f64])
                .style(Style::default().fg(p.muted)),
        )
        .y_axis(
            Axis::default()
                .bounds([0.0, ymax])
                .labels([fmt(0.0), fmt(ymax / 2.0), fmt(ymax)])
                .style(Style::default().fg(p.muted)),
        );
    f.render_widget(chart, area);
}

fn detail(f: &mut Frame, app: &App, c: &Conn, area: Rect, p: &Pal) {
    let title = format!(
        " {} — {}{} ",
        c.server.name,
        c.server.address(),
        if c.agent {
            " · Tersh agent history"
        } else {
            ""
        }
    );
    let b = block(title, p);
    let inner = b.inner(area);
    f.render_widget(b, area);
    let Some(s) = &c.live.snap else {
        let msg = c
            .live
            .error
            .clone()
            .map(|e| format!("error: {e}"))
            .unwrap_or_else(|| "collecting first sample...".into());
        f.render_widget(
            Paragraph::new(msg).style(Style::default().fg(p.muted)),
            inner,
        );
        return;
    };
    let d = &c.live.derived;
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(40), Constraint::Min(20)])
        .split(inner);
    let left = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(4)])
        .split(cols[0]);
    let g = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1); 3])
        .split(left[0]);
    gauge(f, "CPU ", d.cpu_pct, g[0], p);
    gauge(f, "RAM ", d.mem_used_pct, g[1], p);
    gauge(f, "Disk", s.disk_used_pct.map(f64::from), g[2], p);
    let fmt = |o: Option<String>| o.unwrap_or_else(na);
    let kv = |k: &str, v: String| {
        Line::from(vec![
            Span::styled(format!("{k:<10}"), Style::default().fg(p.muted)),
            Span::raw(v),
        ])
    };
    let mut lines = vec![
        kv(
            "load",
            fmt(s
                .load
                .map(|l| format!("{:.2}  {:.2}  {:.2}", l.0, l.1, l.2))),
        ),
        kv("uptime", fmt(s.uptime_secs.map(util::human_duration))),
        kv("temp", fmt(s.temp_c.map(|t| format!("{t:.0} °C")))),
        kv("gpu", fmt(s.gpu_pct.map(|v| format!("{v:.0}%")))),
        kv("processes", fmt(s.processes.map(|n| n.to_string()))),
        kv("net ↓", rate(d.net_rx_per_s)),
        kv("net ↑", rate(d.net_tx_per_s)),
        kv("refresh", format!("{}s  (+ / -)", c.server.refresh_secs)),
    ];
    let alerts: Vec<String> = app
        .alerting
        .iter()
        .filter(|(i, _)| i == &c.server.id)
        .map(|(_, m)| format!("{m:?}"))
        .collect();
    if !alerts.is_empty() {
        lines.push(Line::styled(
            format!("⚠ alert: {}", alerts.join(", ")),
            Style::default().fg(p.warn).add_modifier(Modifier::BOLD),
        ));
    }
    if let Some(e) = &c.live.error {
        lines.push(Line::styled(
            format!("✘ {}", clip(e, 36)),
            Style::default().fg(p.err),
        ));
    }
    f.render_widget(Paragraph::new(lines), left[1]);

    let right = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Ratio(1, 3); 3])
        .split(cols[1]);
    let pct = |v: f64| format!("{v:.0}%");
    line_chart(
        f,
        format!(
            " CPU {} ",
            d.cpu_pct
                .map(|v| format!("{v:.0}%"))
                .unwrap_or_else(|| "n/a".into())
        ),
        vec![("CPU", p.accent, series(&c.live.history.cpu))],
        100.0,
        pct,
        right[0],
        p,
    );
    line_chart(
        f,
        format!(
            " RAM {} ",
            d.mem_used_pct
                .map(|v| format!("{v:.0}%"))
                .unwrap_or_else(|| "n/a".into())
        ),
        vec![("RAM", p.ok, series(&c.live.history.mem))],
        100.0,
        pct,
        right[1],
        p,
    );
    let h = &c.live.history;
    let top = h
        .net_rx
        .iter()
        .chain(h.net_tx.iter())
        .cloned()
        .fold(0.0_f64, f64::max);
    let ymax = (top * 1.2).max(1024.0);
    line_chart(
        f,
        " Network  ↓ received (accent)   ↑ sent (yellow) ".to_string(),
        vec![
            ("↓", p.accent, series(&h.net_rx)),
            ("↑", p.warn, series(&h.net_tx)),
        ],
        ymax,
        |v| format!("{}/s", util::human_bytes(v)),
        right[2],
        p,
    );
}

fn dashboard(f: &mut Frame, app: &App, area: Rect, p: &Pal) {
    let mut conns: Vec<&Conn> = app.conns.values().collect();
    conns.sort_by(|a, b| a.server.name.cmp(&b.server.name));
    if conns.is_empty() {
        f.render_widget(
            Paragraph::new("No connected server. Go to Servers (F1) and press Enter on one.")
                .block(block(" Dashboard ", p))
                .style(Style::default().fg(p.muted)),
            area,
        );
        return;
    }
    let parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(3)])
        .split(area);
    f.render_widget(
        Paragraph::new(
            " ↑/↓ choose server · + / - refresh · c comparison matrix · x agent details · s DISCONNECT this server",
        )
        .style(Style::default().fg(p.muted)),
        parts[0],
    );
    if app.compare_view {
        compare(f, &conns, parts[1], p);
    } else {
        let ov_h = (conns.len() as u16 + 3).min(9);
        let split = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(ov_h), Constraint::Min(8)])
            .split(parts[1]);
        overview(f, app, &conns, split[0], p);
        if let Some(c) = app
            .active
            .as_ref()
            .and_then(|a| conns.iter().find(|c| &c.server.id == a))
            .or(conns.first())
        {
            if app.ext_view && c.agent_ext.is_some() {
                ui_more::ext_detail(f, c, split[1], p);
            } else {
                detail(f, app, c, split[1], p);
            }
        }
    }
}

/// Servers side by side, one metric per row.
fn compare(f: &mut Frame, conns: &[&Conn], area: Rect, p: &Pal) {
    let pct = |v: Option<f64>| {
        v.map(|x| format!("{x:.0}%"))
            .unwrap_or_else(|| "n/a".into())
    };
    type Getter<'a> = Box<dyn Fn(&Conn) -> String + 'a>;
    let metrics: Vec<(&str, Getter<'_>)> = vec![
        ("CPU", Box::new(|c| pct(c.live.derived.cpu_pct))),
        ("RAM", Box::new(|c| pct(c.live.derived.mem_used_pct))),
        (
            "Disk /",
            Box::new(|c| {
                c.live
                    .snap
                    .as_ref()
                    .and_then(|s| s.disk_used_pct)
                    .map(|v| format!("{v}%"))
                    .unwrap_or_else(|| "n/a".into())
            }),
        ),
        (
            "Load 1m",
            Box::new(|c| {
                c.live
                    .snap
                    .as_ref()
                    .and_then(|s| s.load)
                    .map(|l| format!("{:.2}", l.0))
                    .unwrap_or_else(|| "n/a".into())
            }),
        ),
        (
            "Uptime",
            Box::new(|c| {
                c.live
                    .snap
                    .as_ref()
                    .and_then(|s| s.uptime_secs)
                    .map(util::human_duration)
                    .unwrap_or_else(|| "n/a".into())
            }),
        ),
        (
            "Temp",
            Box::new(|c| {
                c.live
                    .snap
                    .as_ref()
                    .and_then(|s| s.temp_c)
                    .map(|t| format!("{t:.0}°C"))
                    .unwrap_or_else(|| "n/a".into())
            }),
        ),
        (
            "GPU",
            Box::new(|c| pct(c.live.snap.as_ref().and_then(|s| s.gpu_pct))),
        ),
        (
            "Processes",
            Box::new(|c| {
                c.live
                    .snap
                    .as_ref()
                    .and_then(|s| s.processes)
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "n/a".into())
            }),
        ),
        (
            "Net ↓",
            Box::new(|c| {
                c.live
                    .derived
                    .net_rx_per_s
                    .map(|v| format!("{}/s", util::human_bytes(v)))
                    .unwrap_or_else(|| "n/a".into())
            }),
        ),
        (
            "Net ↑",
            Box::new(|c| {
                c.live
                    .derived
                    .net_tx_per_s
                    .map(|v| format!("{}/s", util::human_bytes(v)))
                    .unwrap_or_else(|| "n/a".into())
            }),
        ),
    ];
    let mut header = vec![Cell::from("")];
    header.extend(conns.iter().map(|c| Cell::from(c.server.name.clone())));
    let rows: Vec<Row> = metrics
        .iter()
        .map(|(n, g)| {
            let mut cells = vec![Cell::from(*n).style(Style::default().fg(p.muted))];
            cells.extend(conns.iter().map(|c| Cell::from(g(c))));
            Row::new(cells)
        })
        .collect();
    let widths: Vec<Constraint> = std::iter::once(Constraint::Length(12))
        .chain(conns.iter().map(|_| Constraint::Min(10)))
        .collect();
    f.render_widget(
        Table::new(rows, widths)
            .header(
                Row::new(header).style(Style::default().fg(p.accent).add_modifier(Modifier::BOLD)),
            )
            .block(block(" Comparison ", p)),
        area,
    );
}

fn terminal(f: &mut Frame, app: &mut App, area: Rect, p: &Pal) {
    let Some(id) = app.active.clone() else {
        f.render_widget(
            Paragraph::new("Select a connected server and press 't' in the Servers screen.")
                .block(block(" Terminal ", p))
                .style(Style::default().fg(p.muted)),
            area,
        );
        return;
    };
    let name = app
        .conns
        .get(&id)
        .map(|c| c.server.name.clone())
        .unwrap_or_default();
    let scroll = app
        .conns
        .get(&id)
        .and_then(|c| c.shell.as_ref())
        .map(|s| s.parser.screen().scrollback())
        .unwrap_or(0);
    let b = block(
        format!(
            " {name} — F1-F8 switch · Shift+PgUp/PgDn scroll · drag to copy{} ",
            if scroll > 0 {
                format!(" · scrolled {scroll}")
            } else {
                String::new()
            }
        ),
        p,
    );
    let inner = b.inner(area);
    f.render_widget(b, area);
    app.term_area = inner;
    app.sync_terminal_size(inner.width, inner.height);
    match app.conns.get(&id).and_then(|c| c.shell.as_ref()) {
        Some(s) if !s.closed => {
            term::render(s.parser.screen(), inner, f.buffer_mut());
            if let Some((a, b)) = s.sel {
                let (a, b) = if a <= b { (a, b) } else { (b, a) };
                for row in a.0..=b.0 {
                    let (c0, c1) = (
                        if row == a.0 { a.1 } else { 0 },
                        if row == b.0 {
                            b.1
                        } else {
                            inner.width.saturating_sub(1)
                        },
                    );
                    for col in c0..=c1.min(inner.width.saturating_sub(1)) {
                        if let Some(cell) = f.buffer_mut().cell_mut((inner.x + col, inner.y + row))
                        {
                            cell.set_style(cell.style().add_modifier(Modifier::REVERSED));
                        }
                    }
                }
            }
        }
        Some(_) => f.render_widget(
            Paragraph::new("Session closed. Enter to reopen, Esc to go back.")
                .style(Style::default().fg(p.warn)),
            inner,
        ),
        None => f.render_widget(
            Paragraph::new("Press 't' on a connected server in the Servers screen.")
                .style(Style::default().fg(p.muted)),
            inner,
        ),
    }
}
