//! Exports the current metrics of every connected server to a CSV file.

use crate::common::{register, StaticUi};
use crate::sdk;
use serde_json::Value;
use std::time::Duration;

const HEADER: &str = "server,cpu_pct,mem_used_pct,disk_used_pct,load_1m,uptime_s,temp_c,gpu_pct,processes,net_rx_bytes_s,net_tx_bytes_s";

fn cell(v: &Value) -> String {
    match v {
        Value::Number(n) => n.as_f64().map(|f| format!("{f:.2}")).unwrap_or_default(),
        _ => "n/a".into(),
    }
}

/// One CSV row; server names are quoted so commas cannot break the file.
pub fn row(name: &str, m: &Value) -> String {
    let s = &m["snapshot"];
    let fields = [
        cell(&m["cpu_pct"]),
        cell(&m["mem_used_pct"]),
        cell(&s["disk_used_pct"]),
        cell(&s["load"][0]),
        cell(&s["uptime_secs"]),
        cell(&s["temp_c"]),
        cell(&s["gpu_pct"]),
        cell(&s["processes"]),
        cell(&m["net_rx_per_s"]),
        cell(&m["net_tx_per_s"]),
    ];
    format!("\"{}\",{}", name.replace('"', "\"\""), fields.join(","))
}

fn out_path() -> std::path::PathBuf {
    let dir = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| ".".into());
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    dir.join(format!("tersh-metrics-{t}.csv"))
}

pub fn ui() -> StaticUi {
    StaticUi::commands(&[("export", "Export current metrics to a CSV file")])
}

pub fn run() -> Result<(), String> {
    let mut h = sdk::connect("metrics-export")?;
    register(&mut h, &ui())?;
    loop {
        let Some(ev) = h.next_event(Duration::from_secs(3600))? else {
            continue;
        };
        if ev.name != "command" {
            continue;
        }
        let mut lines = vec![HEADER.to_string()];
        for s in h
            .list_servers()?
            .iter()
            .filter(|s| s["connected"].as_bool() == Some(true))
        {
            if let (Some(id), Some(name)) = (s["id"].as_str(), s["name"].as_str()) {
                if let Ok(m) = h.get_metrics(id) {
                    lines.push(row(name, &m));
                }
            }
        }
        if lines.len() == 1 {
            h.notify("No connected server to export");
            continue;
        }
        let path = out_path();
        match std::fs::write(&path, lines.join("\n") + "\n") {
            Ok(()) => h.notify(&format!("Metrics exported to {}", path.display())),
            Err(e) => h.notify(&format!("Export failed: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_row_handles_missing_values_and_quotes() {
        let m = serde_json::json!({"cpu_pct": 12.345, "mem_used_pct": null, "snapshot": {"disk_used_pct": 40, "load": [0.5, 0.4, 0.3]}, "net_rx_per_s": 1024.0});
        let r = row("we\"b", &m);
        assert!(r.starts_with("\"we\"\"b\",12.35,n/a,40.00,0.50,"), "{r}");
        assert_eq!(r.split(',').count(), HEADER.split(',').count());
    }
}
