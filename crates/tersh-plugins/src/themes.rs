//! Theme plugins: rotate themes by command, or follow day and night.

use crate::common::{register, StaticUi};
use crate::sdk::{self, Host};
use serde_json::json;
use std::time::Duration;

fn theme_list(h: &mut Host) -> Result<(Vec<String>, String), String> {
    let v = h.call("list_themes", json!({}))?;
    let names = v["themes"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Ok((names, v["current"].as_str().unwrap_or("").to_string()))
}

/// Index of the theme to switch to. Pure, tested.
pub fn pick(names: &[String], current: &str, action: &str, seed: u64) -> Option<usize> {
    if names.is_empty() {
        return None;
    }
    let cur = names.iter().position(|n| n == current).unwrap_or(0);
    Some(match action {
        "next" => (cur + 1) % names.len(),
        "prev" => (cur + names.len() - 1) % names.len(),
        _ => {
            let i = (seed % names.len() as u64) as usize;
            if i == cur {
                (i + 1) % names.len()
            } else {
                i
            }
        }
    })
}

pub fn rotator_ui() -> StaticUi {
    StaticUi::commands(&[
        ("next", "Next theme"),
        ("prev", "Previous theme"),
        ("random", "Random theme"),
    ])
}

pub fn rotator() -> Result<(), String> {
    let mut h = sdk::connect("theme-rotator")?;
    register(&mut h, &rotator_ui())?;
    loop {
        let Some(ev) = h.next_event(Duration::from_secs(3600))? else {
            continue;
        };
        if ev.name != "command" {
            continue;
        }
        let (names, current) = theme_list(&mut h)?;
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u64)
            .unwrap_or(0);
        if let Some(i) = pick(
            &names,
            &current,
            ev.data["name"].as_str().unwrap_or(""),
            seed,
        ) {
            if h.call("set_theme", json!({ "name": names[i] })).is_ok() {
                h.notify(&format!("Theme: {}", names[i]));
            }
        }
    }
}

fn local_hour() -> Option<u32> {
    #[cfg(windows)]
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", "(Get-Date).Hour"])
        .output()
        .ok()?;
    #[cfg(not(windows))]
    let out = std::process::Command::new("date")
        .arg("+%H")
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

pub fn is_day(hour: u32) -> bool {
    (7..19).contains(&hour)
}

pub fn by_time() -> Result<(), String> {
    let mut h = sdk::connect("theme-by-time")?;
    for (n, t) in [
        ("toggle", "Toggle automatic day/night theme"),
        ("set_day", "Use the current theme for daytime"),
        ("set_night", "Use the current theme for night"),
    ] {
        h.call("add_command", json!({ "name": n, "title": t }))?;
    }
    let (mut day, mut night) = ("tersh-light".to_string(), "tersh-dark".to_string());
    let (mut enabled, mut applied) = (false, String::new());
    loop {
        if let Some(ev) = h.next_event(Duration::from_secs(60))? {
            if ev.name == "command" {
                match ev.data["name"].as_str().unwrap_or("") {
                    "toggle" => {
                        enabled = !enabled;
                        applied.clear();
                        h.notify(&format!(
                            "Automatic day/night theme: {} (day {day}, night {night})",
                            if enabled { "on" } else { "off" }
                        ));
                    }
                    "set_day" => {
                        day = theme_list(&mut h)?.1;
                        h.notify(&format!("Daytime theme: {day}"));
                        applied.clear();
                    }
                    "set_night" => {
                        night = theme_list(&mut h)?.1;
                        h.notify(&format!("Night theme: {night}"));
                        applied.clear();
                    }
                    _ => {}
                }
            }
        }
        if enabled {
            if let Some(hour) = local_hour() {
                let want = if is_day(hour) { &day } else { &night };
                if *want != applied && h.call("set_theme", json!({ "name": want })).is_ok() {
                    applied = want.clone();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<String> {
        ["a", "b", "c"].iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn rotation_wraps_and_random_changes_theme() {
        assert_eq!(pick(&names(), "c", "next", 0), Some(0));
        assert_eq!(pick(&names(), "a", "prev", 0), Some(2));
        assert_eq!(
            pick(&names(), "b", "random", 4),
            Some(1 + 1),
            "same index is skipped"
        );
        assert_eq!(pick(&[], "a", "next", 0), None);
    }

    #[test]
    fn day_window() {
        assert!(is_day(7) && is_day(18) && !is_day(19) && !is_day(3));
    }
}
