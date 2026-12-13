//! Theme forge: builds a complete theme from one accent color, with a live
//! preview applied to the whole interface while you decide.

use crate::common::{register, StaticUi};
use crate::sdk;
use serde_json::{json, Value};
use std::time::Duration;

pub fn ui() -> StaticUi {
    StaticUi::commands(&[(
        "forge",
        "Create a theme from an accent color (live preview)",
    )])
}

fn parse_hex(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.trim().strip_prefix('#').unwrap_or(s.trim());
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    Some((
        u8::from_str_radix(&h[0..2], 16).ok()?,
        u8::from_str_radix(&h[2..4], 16).ok()?,
        u8::from_str_radix(&h[4..6], 16).ok()?,
    ))
}

fn to_hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let l = (mx + mn) / 2.0;
    if (mx - mn).abs() < 1e-9 {
        return (0.0, 0.0, l);
    }
    let d = mx - mn;
    let s = if l > 0.5 {
        d / (2.0 - mx - mn)
    } else {
        d / (mx + mn)
    };
    let h = if mx == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

fn hsl_to_hex(h: f64, s: f64, l: f64) -> String {
    let (h, s, l) = (h.rem_euclid(360.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let q = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    to_hex(q(r), q(g), q(b))
}

/// Nine-role palette around `accent`; `variant` changes how tinted the surfaces are.
pub fn generate(accent: &str, dark: bool, variant: usize) -> Option<Value> {
    let (r, g, b) = parse_hex(accent)?;
    let (hue, _, _) = rgb_to_hsl(r, g, b);
    let (tint, fg_boost): (f64, f64) =
        [(0.25, 0.0), (0.45, 0.0), (0.10, 0.0), (0.25, 0.06)][variant % 4];
    let p = |h: f64, s: f64, l: f64| hsl_to_hex(h, s, l);
    let c = if dark {
        json!({
            "background": p(hue, tint, 0.08), "foreground": p(hue, 0.15, (0.88 + fg_boost).min(0.97)), "accent": to_hex(r, g, b),
            "muted": p(hue, 0.10, 0.55), "success": p(140.0, 0.55, 0.60), "warning": p(40.0, 0.85, 0.62), "error": p(5.0, 0.75, 0.63),
            "border": p(hue, tint * 0.8, 0.18), "selection": p(hue, tint * 1.2, 0.16),
        })
    } else {
        json!({
            "background": p(hue, tint * 1.2, 0.97), "foreground": p(hue, 0.25, (0.15 - fg_boost).max(0.03)), "accent": to_hex(r, g, b),
            "muted": p(hue, 0.10, 0.45), "success": p(140.0, 0.60, 0.30), "warning": p(38.0, 0.90, 0.35), "error": p(5.0, 0.70, 0.42),
            "border": p(hue, tint * 0.8, 0.85), "selection": p(hue, tint * 1.6, 0.90),
        })
    };
    Some(c)
}

pub fn run() -> Result<(), String> {
    let mut h = sdk::connect("theme-forge")?;
    register(&mut h, &ui())?;
    loop {
        let Some(ev) = h.next_event(Duration::from_secs(3600))? else {
            continue;
        };
        if ev.name != "command" {
            continue;
        }
        let Some(accent) = h.ask("Accent color (#rrggbb)", "#5ac8fa", false)? else {
            continue;
        };
        if parse_hex(&accent).is_none() {
            h.notify("That is not a #rrggbb color");
            continue;
        }
        let dark = h
            .ask("Dark or light? (dark / light)", "dark", false)?
            .map(|s| !s.to_lowercase().starts_with('l'))
            .unwrap_or(true);
        let mut variant = 0;
        loop {
            let colors = generate(&accent, dark, variant).ok_or("bad accent")?;
            h.call("preview_theme", json!({ "colors": colors }))?;
            let answer = h.ask(&format!("Live preview, variation {}. Type a name to save it, n for another variation, empty to cancel", variant % 4 + 1), "", false)?;
            match answer.as_deref().map(str::trim) {
                None => {
                    h.call("preview_theme", json!({ "colors": null }))?;
                    break;
                }
                Some("n") => variant += 1,
                Some(name) => {
                    let saved = h.call("save_theme", json!({ "name": name, "colors": colors }));
                    h.call("preview_theme", json!({ "colors": null }))?;
                    match saved {
                        Ok(_) => {
                            let _ = h.call("set_theme", json!({ "name": name }));
                            h.notify(&format!("Theme '{name}' saved and applied"));
                        }
                        Err(e) => h.notify(&format!("cannot save the theme: {e}")),
                    }
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_are_complete_and_keep_the_accent() {
        for dark in [true, false] {
            for v in 0..4 {
                let c = generate("#5ac8fa", dark, v).unwrap();
                for role in [
                    "background",
                    "foreground",
                    "accent",
                    "muted",
                    "success",
                    "warning",
                    "error",
                    "border",
                    "selection",
                ] {
                    assert!(parse_hex(c[role].as_str().unwrap()).is_some(), "{role}");
                }
                assert_eq!(c["accent"], "#5ac8fa");
            }
        }
        assert!(generate("nope", true, 0).is_none());
    }

    #[test]
    fn dark_is_darker_than_light() {
        let lum = |c: &Value| {
            let (r, g, b) = parse_hex(c["background"].as_str().unwrap()).unwrap();
            r as u32 + g as u32 + b as u32
        };
        assert!(
            lum(&generate("#ff8800", true, 0).unwrap())
                < lum(&generate("#ff8800", false, 0).unwrap())
        );
    }

    #[test]
    fn hsl_roundtrip_is_close() {
        let (h, s, l) = rgb_to_hsl(90, 200, 250);
        let back = parse_hex(&hsl_to_hex(h, s, l)).unwrap();
        assert!(
            (back.0 as i32 - 90).abs() <= 2
                && (back.1 as i32 - 200).abs() <= 2
                && (back.2 as i32 - 250).abs() <= 2
        );
    }
}
