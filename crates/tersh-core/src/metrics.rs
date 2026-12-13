//! Parsing of remote metrics. The remote side only runs read-only commands
//! (`/proc`, `df`, `uptime`); every value is `Option` so an unavailable metric
//! is reported as such and never invented.

use std::collections::VecDeque;

/// One shell command that prints all sections, each introduced by `@@name`.
/// Every sub-command is allowed to fail silently: a missing file just means
/// the section is empty and the metric is shown as unavailable.
pub const PROBE_COMMAND: &str = "LC_ALL=C; \
echo @@stat; head -n1 /proc/stat 2>/dev/null; \
echo @@mem; cat /proc/meminfo 2>/dev/null | head -n 6; \
echo @@load; cat /proc/loadavg 2>/dev/null; \
echo @@uptime; cat /proc/uptime 2>/dev/null; \
echo @@disk; df -kP / 2>/dev/null | tail -n 1; \
echo @@net; cat /proc/net/dev 2>/dev/null; \
echo @@temp; cat /sys/class/thermal/thermal_zone0/temp 2>/dev/null; \
echo @@gpu; command -v nvidia-smi >/dev/null 2>&1 && nvidia-smi --query-gpu=utilization.gpu --format=csv,noheader,nounits 2>/dev/null | head -n 1; \
echo @@procs; echo $(( $(ls -d /proc/[0-9]* 2>/dev/null | wc -l) + 1 )); \
echo @@end";

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CpuTimes {
    pub idle: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    pub cpu_times: Option<CpuTimes>,
    pub mem_total_kb: Option<u64>,
    pub mem_available_kb: Option<u64>,
    pub load: Option<(f64, f64, f64)>,
    pub uptime_secs: Option<u64>,
    pub disk_used_pct: Option<u8>,
    pub disk_total_kb: Option<u64>,
    pub net_rx_bytes: Option<u64>,
    pub net_tx_bytes: Option<u64>,
    pub temp_c: Option<f64>,
    pub gpu_pct: Option<f64>,
    pub processes: Option<u64>,
}

fn sections(out: &str) -> std::collections::HashMap<&str, Vec<&str>> {
    let mut map = std::collections::HashMap::new();
    let mut cur: Option<&str> = None;
    for line in out.lines() {
        if let Some(name) = line.strip_prefix("@@") {
            cur = Some(name.trim());
            map.entry(name.trim()).or_insert_with(Vec::new);
        } else if let Some(c) = cur {
            if let Some(v) = map.get_mut(c) {
                v.push(line);
            }
        }
    }
    map
}

pub fn parse(out: &str) -> Snapshot {
    let s = sections(out);
    let mut snap = Snapshot::default();

    if let Some(l) = s.get("stat").and_then(|v| v.first()) {
        let f: Vec<u64> = l
            .split_whitespace()
            .skip(1)
            .filter_map(|x| x.parse().ok())
            .collect();
        if f.len() >= 4 {
            let idle = f[3] + f.get(4).copied().unwrap_or(0);
            snap.cpu_times = Some(CpuTimes {
                idle,
                total: f.iter().sum(),
            });
        }
    }
    if let Some(v) = s.get("mem") {
        let find = |k: &str| {
            v.iter()
                .find(|l| l.starts_with(k))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|x| x.parse().ok())
        };
        snap.mem_total_kb = find("MemTotal:");
        snap.mem_available_kb = find("MemAvailable:").or_else(|| find("MemFree:"));
    }
    if let Some(l) = s.get("load").and_then(|v| v.first()) {
        let f: Vec<f64> = l
            .split_whitespace()
            .take(3)
            .filter_map(|x| x.parse().ok())
            .collect();
        if f.len() == 3 {
            snap.load = Some((f[0], f[1], f[2]));
        }
    }
    snap.uptime_secs = s
        .get("uptime")
        .and_then(|v| v.first())
        .and_then(|l| l.split_whitespace().next())
        .and_then(|x| x.parse::<f64>().ok())
        .map(|x| x as u64);
    if let Some(l) = s.get("disk").and_then(|v| v.first()) {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() >= 5 {
            snap.disk_total_kb = f[1].parse().ok();
            snap.disk_used_pct = f[4].trim_end_matches('%').parse().ok();
        }
    }
    if let Some(v) = s.get("net") {
        let (mut rx, mut tx, mut any) = (0u64, 0u64, false);
        for l in v {
            if let Some((iface, rest)) = l.split_once(':') {
                if iface.trim() == "lo" {
                    continue;
                }
                let f: Vec<u64> = rest
                    .split_whitespace()
                    .filter_map(|x| x.parse().ok())
                    .collect();
                if f.len() >= 9 {
                    rx += f[0];
                    tx += f[8];
                    any = true;
                }
            }
        }
        if any {
            snap.net_rx_bytes = Some(rx);
            snap.net_tx_bytes = Some(tx);
        }
    }
    snap.temp_c = s
        .get("temp")
        .and_then(|v| v.first())
        .and_then(|l| l.trim().parse::<f64>().ok())
        .map(|m| m / 1000.0);
    snap.gpu_pct = s
        .get("gpu")
        .and_then(|v| v.first())
        .and_then(|l| l.trim().parse().ok());
    snap.processes = s
        .get("procs")
        .and_then(|v| v.first())
        .and_then(|l| l.trim().parse::<u64>().ok())
        .map(|n| n.saturating_sub(1));
    snap
}

/// Values derived from two consecutive snapshots.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Derived {
    pub cpu_pct: Option<f64>,
    pub mem_used_pct: Option<f64>,
    pub net_rx_per_s: Option<f64>,
    pub net_tx_per_s: Option<f64>,
}

pub fn derive(prev: Option<&Snapshot>, cur: &Snapshot, dt_secs: f64) -> Derived {
    let mut d = Derived::default();
    if let (Some(p), Some(c)) = (
        prev.and_then(|p| p.cpu_times.as_ref()),
        cur.cpu_times.as_ref(),
    ) {
        let dt = c.total.saturating_sub(p.total);
        let di = c.idle.saturating_sub(p.idle);
        if dt > 0 {
            d.cpu_pct = Some(100.0 * (dt - di.min(dt)) as f64 / dt as f64);
        }
    }
    if let (Some(t), Some(a)) = (cur.mem_total_kb, cur.mem_available_kb) {
        if t > 0 {
            d.mem_used_pct = Some(100.0 * (t.saturating_sub(a)) as f64 / t as f64);
        }
    }
    if dt_secs > 0.0 {
        if let (Some(p), Some(c)) = (prev.and_then(|p| p.net_rx_bytes), cur.net_rx_bytes) {
            d.net_rx_per_s = Some(c.saturating_sub(p) as f64 / dt_secs);
        }
        if let (Some(p), Some(c)) = (prev.and_then(|p| p.net_tx_bytes), cur.net_tx_bytes) {
            d.net_tx_per_s = Some(c.saturating_sub(p) as f64 / dt_secs);
        }
    }
    d
}

/// Bounded history used for live graphs (session only, nothing persisted).
#[derive(Debug, Clone)]
pub struct History {
    cap: usize,
    pub cpu: VecDeque<f64>,
    pub mem: VecDeque<f64>,
    pub net_rx: VecDeque<f64>,
    pub net_tx: VecDeque<f64>,
}

impl History {
    pub fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            cpu: VecDeque::new(),
            mem: VecDeque::new(),
            net_rx: VecDeque::new(),
            net_tx: VecDeque::new(),
        }
    }
    pub fn push(&mut self, d: &Derived) {
        fn p(q: &mut VecDeque<f64>, v: Option<f64>, cap: usize) {
            if let Some(v) = v {
                if q.len() == cap {
                    q.pop_front();
                }
                q.push_back(v);
            }
        }
        p(&mut self.cpu, d.cpu_pct, self.cap);
        p(&mut self.mem, d.mem_used_pct, self.cap);
        p(&mut self.net_rx, d.net_rx_per_s, self.cap);
        p(&mut self.net_tx, d.net_tx_per_s, self.cap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "@@stat\ncpu  100 0 100 800 0 0 0 0 0 0\n@@mem\nMemTotal: 1000 kB\nMemFree: 100 kB\nMemAvailable: 400 kB\n@@load\n0.50 0.40 0.30 1/100 1234\n@@uptime\n3600.55 100.0\n@@disk\n/dev/sda1 1000000 400000 600000 40% /\n@@net\nInter-| Receive\n face |bytes\n  lo: 5 0 0 0 0 0 0 0 5 0 0 0 0 0 0 0\neth0: 1000 1 0 0 0 0 0 0 2000 1 0 0 0 0 0 0\n@@temp\n45000\n@@gpu\n\n@@procs\n101\n@@end\n";

    #[test]
    fn parses_full_sample() {
        let s = parse(SAMPLE);
        assert_eq!(s.mem_total_kb, Some(1000));
        assert_eq!(s.load, Some((0.5, 0.4, 0.3)));
        assert_eq!(s.uptime_secs, Some(3600));
        assert_eq!(s.disk_used_pct, Some(40));
        assert_eq!(s.net_rx_bytes, Some(1000));
        assert_eq!(s.net_tx_bytes, Some(2000));
        assert_eq!(s.temp_c, Some(45.0));
        assert_eq!(s.processes, Some(100));
        assert_eq!(
            s.gpu_pct, None,
            "empty nvidia-smi output must stay unavailable"
        );
    }

    #[test]
    fn missing_sections_stay_none() {
        let s = parse("@@stat\n@@mem\n@@end\n");
        assert_eq!(s, Snapshot::default());
    }

    #[test]
    fn cpu_and_net_derivation() {
        let a = parse(SAMPLE);
        let mut b = a.clone();
        b.cpu_times = Some(CpuTimes {
            idle: 900,
            total: 1200,
        });
        b.net_rx_bytes = Some(3000);
        let d = derive(Some(&a), &b, 2.0);
        assert!((d.cpu_pct.unwrap() - 50.0).abs() < 1e-9);
        assert_eq!(d.net_rx_per_s, Some(1000.0));
        assert!((d.mem_used_pct.unwrap() - 60.0).abs() < 1e-9);
        assert_eq!(derive(None, &b, 1.0).cpu_pct, None);
    }

    #[test]
    fn history_is_bounded() {
        let mut h = History::new(3);
        for i in 0..10 {
            h.push(&Derived {
                cpu_pct: Some(i as f64),
                ..Default::default()
            });
        }
        assert_eq!(h.cpu.len(), 3);
        assert_eq!(h.cpu.back(), Some(&9.0));
        assert!(h.mem.is_empty());
    }
}
