//! Session journal: records connection events and alerts for this session.

use crate::sdk;
use serde_json::json;
use std::time::Duration;

fn hms() -> String {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        % 86400;
    format!("{:02}:{:02}:{:02} UTC", s / 3600, s % 3600 / 60, s % 60)
}

/// Human line for an event, or None when it is not one we record.
pub fn describe(name: &str, data: &serde_json::Value) -> Option<String> {
    let who = data["name"]
        .as_str()
        .or_else(|| data["server"].as_str())
        .unwrap_or("?");
    Some(match name {
        "server_connected" => format!("● connected      {who}"),
        "server_disconnected" => format!("○ disconnected   {who}"),
        "alert" => format!(
            "⚠ alert          {who}: {} at {:.0}",
            data["metric"].as_str().unwrap_or("?"),
            data["value"].as_f64().unwrap_or(0.0)
        ),
        _ => return None,
    })
}

pub fn run() -> Result<(), String> {
    let mut h = sdk::connect("session-journal")?;
    h.call(
        "add_command",
        json!({ "name": "show", "title": "Show the session journal" }),
    )?;
    let mut log: Vec<String> = Vec::new();
    loop {
        let Some(ev) = h.next_event(Duration::from_secs(3600))? else {
            continue;
        };
        if ev.name == "command" {
            let text = if log.is_empty() {
                "Nothing recorded yet.".to_string()
            } else {
                log.join("\n")
            };
            h.show_text("Session journal", &text);
        } else if let Some(line) = describe(&ev.name, &ev.data) {
            log.push(format!("{}  {line}", hms()));
            if log.len() > 300 {
                log.remove(0);
            }
            let recent = log
                .iter()
                .rev()
                .take(12)
                .rev()
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
            h.call("add_view", json!({ "view": "journal", "title": "Session journal (latest)", "text": recent, "series": [] }))?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_known_events_only() {
        assert!(describe("server_connected", &json!({"name": "web"}))
            .unwrap()
            .contains("web"));
        assert!(describe(
            "alert",
            &json!({"server": "db", "metric": "Cpu", "value": 93.4})
        )
        .unwrap()
        .contains("Cpu at 93"));
        assert!(describe("other", &json!({})).is_none());
    }
}
