//! Fleet summary: one-line dashboard panel plus a per-server overview view.

use crate::sdk;
use serde_json::{json, Value};
use std::time::Duration;

/// Builds the panel line and the per-server rows from list_servers + metrics.
pub struct Summary {
    pub panel: String,
    pub rows: Vec<String>,
    pub avg_cpu: Option<f64>,
}

pub fn summarize(servers: &[Value], metrics: &[(String, Value)]) -> Summary {
    let total = servers.len();
    let connected = servers
        .iter()
        .filter(|s| s["connected"].as_bool() == Some(true))
        .count();
    let (mut cpu_sum, mut cpu_n, mut mem_sum, mut mem_n) = (0.0, 0, 0.0, 0);
    let mut busiest: Option<(String, f64)> = None;
    let mut rows = Vec::new();
    for (name, m) in metrics {
        let cpu = m["cpu_pct"].as_f64();
        let mem = m["mem_used_pct"].as_f64();
        let disk = m["snapshot"]["disk_used_pct"].as_f64();
        if let Some(c) = cpu {
            cpu_sum += c;
            cpu_n += 1;
            if busiest.as_ref().is_none_or(|b| c > b.1) {
                busiest = Some((name.clone(), c));
            }
        }
        if let Some(v) = mem {
            mem_sum += v;
            mem_n += 1;
        }
        let f = |v: Option<f64>| {
            v.map(|x| format!("{x:.0}%"))
                .unwrap_or_else(|| "n/a".into())
        };
        rows.push(format!(
            "{name:<20} cpu {:>5}  ram {:>5}  disk {:>5}",
            f(cpu),
            f(mem),
            f(disk)
        ));
    }
    let avg_cpu = (cpu_n > 0).then_some(cpu_sum / cpu_n as f64);
    let mut panel = format!("{connected}/{total} connected");
    if let Some(c) = avg_cpu {
        panel += &format!(" · avg CPU {c:.0}%");
    }
    if mem_n > 0 {
        panel += &format!(" · avg RAM {:.0}%", mem_sum / mem_n as f64);
    }
    if let Some((n, c)) = busiest {
        panel += &format!(" · busiest {n} ({c:.0}%)");
    }
    if connected == 0 {
        panel = format!("{total} servers, none connected");
    }
    Summary {
        panel,
        rows,
        avg_cpu,
    }
}

pub fn run() -> Result<(), String> {
    let mut h = sdk::connect("fleet-summary")?;
    let mut history: Vec<f64> = Vec::new();
    loop {
        let servers = h.list_servers()?;
        let mut metrics = Vec::new();
        for s in servers
            .iter()
            .filter(|s| s["connected"].as_bool() == Some(true))
        {
            if let (Some(id), Some(name)) = (s["id"].as_str(), s["name"].as_str()) {
                if let Ok(m) = h.get_metrics(id) {
                    metrics.push((name.to_string(), m));
                }
            }
        }
        let sum = summarize(&servers, &metrics);
        if let Some(c) = sum.avg_cpu {
            history.push(c);
            if history.len() > 120 {
                history.remove(0);
            }
        }
        h.call(
            "add_panel",
            json!({ "panel": "fleet", "title": "Fleet", "text": sum.panel }),
        )?;
        h.call("add_view", json!({ "view": "overview", "title": "Fleet overview (average CPU graph)", "text": sum.rows.join("\n"), "series": history }))?;
        h.next_event(Duration::from_secs(5))?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_math() {
        let servers = vec![
            json!({"connected": true}),
            json!({"connected": true}),
            json!({"connected": false}),
        ];
        let metrics = vec![
            (
                "a".to_string(),
                json!({"cpu_pct": 10.0, "mem_used_pct": 40.0, "snapshot": {"disk_used_pct": 20}}),
            ),
            (
                "b".to_string(),
                json!({"cpu_pct": 50.0, "mem_used_pct": null, "snapshot": {}}),
            ),
        ];
        let s = summarize(&servers, &metrics);
        assert!(
            s.panel.contains("2/3 connected")
                && s.panel.contains("avg CPU 30%")
                && s.panel.contains("busiest b (50%)"),
            "{}",
            s.panel
        );
        assert_eq!(s.rows.len(), 2);
        assert!(s.rows[1].contains("ram   n/a"));
    }

    #[test]
    fn nothing_connected() {
        let s = summarize(&[json!({"connected": false})], &[]);
        assert_eq!(s.panel, "1 servers, none connected");
        assert!(s.avg_cpu.is_none());
    }
}
