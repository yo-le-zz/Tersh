//! Metrics collection from /proc and a few cached commands. Everything is
//! best effort: a missing source simply leaves its field empty.

use std::collections::HashMap;
use std::process::Command;
use std::time::Instant;
use tersh_core::agent::{DiskInfo, Extended, GpuInfo, NetInfo, ProcInfo, Sample};
use tersh_core::discovery::Info;
use tersh_core::{b64, metrics};

fn read(p: &str) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).output().ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

fn in_path(tool: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(tool).is_file()))
}

/// Parses `cpu`/`cpuN` lines of /proc/stat into (idle, total) pairs; index 0 is the whole machine.
pub fn parse_cpu(stat: &str) -> Vec<(u64, u64)> {
    stat.lines()
        .filter(|l| l.starts_with("cpu"))
        .map(|l| {
            let f: Vec<u64> = l
                .split_whitespace()
                .skip(1)
                .filter_map(|x| x.parse().ok())
                .collect();
            let idle = f.get(3).copied().unwrap_or(0) + f.get(4).copied().unwrap_or(0);
            (idle, f.iter().sum())
        })
        .collect()
}

pub fn pct(prev: (u64, u64), cur: (u64, u64)) -> f64 {
    let dt = cur.1.saturating_sub(prev.1);
    let di = cur.0.saturating_sub(prev.0).min(dt);
    if dt == 0 {
        0.0
    } else {
        100.0 * (dt - di) as f64 / dt as f64
    }
}

/// (comm, ticks, rss pages) from a /proc/<pid>/stat line; robust to spaces in the name.
pub fn parse_proc_stat(line: &str) -> Option<(String, u64, u64)> {
    let open = line.find('(')?;
    let close = line.rfind(')')?;
    let rest: Vec<&str> = line.get(close + 2..)?.split_whitespace().collect();
    let utime: u64 = rest.get(11)?.parse().ok()?;
    let stime: u64 = rest.get(12)?.parse().ok()?;
    let rss: u64 = rest.get(21)?.parse().ok()?;
    Some((line.get(open + 1..close)?.to_string(), utime + stime, rss))
}

fn meminfo() -> HashMap<String, u64> {
    read("/proc/meminfo")
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            Some((k.to_string(), v.split_whitespace().next()?.parse().ok()?))
        })
        .collect()
}

fn parse_df(out: &str) -> Vec<DiskInfo> {
    out.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() >= 6).then(|| DiskInfo {
                mount: f[5].to_string(),
                used_pct: f[4].trim_end_matches('%').parse().unwrap_or(0.0),
                total_kb: f[1].parse().unwrap_or(0),
            })
        })
        .collect()
}

pub struct Collector {
    prev_cpu: Vec<(u64, u64)>,
    prev_net: HashMap<String, (u64, u64)>,
    prev_procs: HashMap<u32, u64>,
    prev_at: Option<Instant>,
    page_kb: u64,
    disks: Option<(Instant, Vec<DiskInfo>)>,
    containers: Option<(Instant, Option<u32>)>,
    gpu: Option<(Instant, Option<GpuInfo>)>,
    has_docker: bool,
    has_nvidia: bool,
}

impl Collector {
    pub fn new() -> Self {
        let page_kb = run("getconf", &["PAGESIZE"])
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(|b| b / 1024)
            .unwrap_or(4);
        Self {
            prev_cpu: Vec::new(),
            prev_net: HashMap::new(),
            prev_procs: HashMap::new(),
            prev_at: None,
            page_kb,
            disks: None,
            containers: None,
            gpu: None,
            has_docker: in_path("docker"),
            has_nvidia: in_path("nvidia-smi"),
        }
    }

    fn disks(&mut self) -> Vec<DiskInfo> {
        if self
            .disks
            .as_ref()
            .is_none_or(|(t, _)| t.elapsed().as_secs() >= 30)
        {
            let out = run(
                "df",
                &[
                    "-kP", "-x", "tmpfs", "-x", "devtmpfs", "-x", "squashfs", "-x", "overlay",
                ],
            )
            .unwrap_or_default();
            self.disks = Some((Instant::now(), parse_df(&out)));
        }
        self.disks.as_ref().map(|d| d.1.clone()).unwrap_or_default()
    }

    fn containers(&mut self) -> Option<u32> {
        if !self.has_docker {
            return None;
        }
        if self
            .containers
            .as_ref()
            .is_none_or(|(t, _)| t.elapsed().as_secs() >= 30)
        {
            let n = run("docker", &["ps", "-q"])
                .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count() as u32);
            self.containers = Some((Instant::now(), n));
        }
        self.containers.as_ref().and_then(|c| c.1)
    }

    fn gpu(&mut self) -> Option<GpuInfo> {
        if !self.has_nvidia {
            return None;
        }
        if self
            .gpu
            .as_ref()
            .is_none_or(|(t, _)| t.elapsed().as_secs() >= 5)
        {
            let g = run(
                "nvidia-smi",
                &[
                    "--query-gpu=utilization.gpu,memory.used,memory.total,temperature.gpu",
                    "--format=csv,noheader,nounits",
                ],
            )
            .and_then(|s| {
                let f: Vec<f64> = s
                    .lines()
                    .next()?
                    .split(',')
                    .filter_map(|x| x.trim().parse().ok())
                    .collect();
                (f.len() >= 3).then(|| GpuInfo {
                    util_pct: f[0],
                    mem_used_mb: f[1],
                    mem_total_mb: f[2],
                    temp_c: f.get(3).copied(),
                })
            });
            self.gpu = Some((Instant::now(), g));
        }
        self.gpu.as_ref().and_then(|g| g.1.clone())
    }

    pub fn sample(&mut self) -> Sample {
        let now = Instant::now();
        let dt = self
            .prev_at
            .map(|t| now.duration_since(t).as_secs_f64())
            .unwrap_or(0.0);
        let stat = read("/proc/stat");
        let cpu = parse_cpu(&stat);
        let mem = meminfo();
        let g = |k: &str| mem.get(k).copied().unwrap_or(0);
        let total_kb = g("MemTotal");

        let cores: Vec<f64> = if self.prev_cpu.len() == cpu.len() {
            cpu.iter()
                .zip(&self.prev_cpu)
                .skip(1)
                .map(|(c, p)| pct(*p, *c))
                .collect()
        } else {
            Vec::new()
        };
        let total_delta = match (cpu.first(), self.prev_cpu.first()) {
            (Some(c), Some(p)) => c.1.saturating_sub(p.1),
            _ => 0,
        };
        let ncores = cpu.len().saturating_sub(1).max(1) as f64;

        // Processes: CPU share since the previous sample, resident memory.
        let mut procs: Vec<ProcInfo> = Vec::new();
        let mut new_prev = HashMap::new();
        let mut procs_total = 0u32;
        if let Ok(rd) = std::fs::read_dir("/proc") {
            for e in rd.flatten() {
                let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else {
                    continue;
                };
                procs_total += 1;
                let Some((name, ticks, rss)) = std::fs::read_to_string(e.path().join("stat"))
                    .ok()
                    .and_then(|l| parse_proc_stat(&l))
                else {
                    continue;
                };
                let cpu_pct = match (self.prev_procs.get(&pid), total_delta) {
                    (Some(p), d) if d > 0 => {
                        ticks.saturating_sub(*p) as f64 / d as f64 * 100.0 * ncores
                    }
                    _ => 0.0,
                };
                new_prev.insert(pid, ticks);
                let mem_pct = if total_kb > 0 {
                    (rss * self.page_kb) as f64 / total_kb as f64 * 100.0
                } else {
                    0.0
                };
                procs.push(ProcInfo {
                    pid,
                    name,
                    cpu_pct,
                    mem_pct,
                });
            }
        }
        procs.sort_by(|a, b| {
            b.cpu_pct
                .partial_cmp(&a.cpu_pct)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(
                    b.mem_pct
                        .partial_cmp(&a.mem_pct)
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
        });
        procs.truncate(10);
        self.prev_procs = new_prev;

        // Network rates per interface.
        let netdev = read("/proc/net/dev");
        let mut nets = Vec::new();
        let mut cur_net = HashMap::new();
        for l in netdev.lines() {
            let Some((iface, rest)) = l.split_once(':') else {
                continue;
            };
            let iface = iface.trim();
            if iface == "lo" {
                continue;
            }
            let f: Vec<u64> = rest
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            if f.len() < 9 {
                continue;
            }
            if let (Some(p), true) = (self.prev_net.get(iface), dt > 0.0) {
                nets.push(NetInfo {
                    iface: iface.to_string(),
                    rx_s: f[0].saturating_sub(p.0) as f64 / dt,
                    tx_s: f[8].saturating_sub(p.1) as f64 / dt,
                });
            }
            cur_net.insert(iface.to_string(), (f[0], f[8]));
        }
        self.prev_net = cur_net;

        let temps: Vec<(String, f64)> = (0..16)
            .filter_map(|i| {
                let base = format!("/sys/class/thermal/thermal_zone{i}");
                let t: f64 = read(&format!("{base}/temp")).trim().parse().ok()?;
                Some((read(&format!("{base}/type")).trim().to_string(), t / 1000.0))
            })
            .collect();

        let disks = self.disks();
        let gpu = self.gpu();
        let containers = self.containers();

        // Reuse the tested probe parser for the compact snapshot.
        let root = disks.iter().find(|d| d.mount == "/");
        let df_line = root
            .map(|d| format!("x {} 0 0 {:.0}% /", d.total_kb, d.used_pct))
            .unwrap_or_default();
        let mem6: String = read("/proc/meminfo")
            .lines()
            .take(6)
            .collect::<Vec<_>>()
            .join("\n");
        let probe = format!(
            "@@stat\n{}\n@@mem\n{}\n@@load\n{}\n@@uptime\n{}\n@@disk\n{}\n@@net\n{}\n@@temp\n{}\n@@gpu\n{}\n@@procs\n{}\n@@end\n",
            stat.lines().next().unwrap_or(""), mem6, read("/proc/loadavg").trim(), read("/proc/uptime").trim(), df_line, netdev,
            temps.first().map(|t| format!("{:.0}", t.1 * 1000.0)).unwrap_or_default(),
            gpu.as_ref().map(|g| format!("{:.0}", g.util_pct)).unwrap_or_default(), procs_total + 1
        );
        let snap = metrics::parse(&probe);

        let ext = Extended {
            cores,
            mem_total_kb: total_kb,
            mem_used_kb: total_kb.saturating_sub(g("MemAvailable")),
            mem_cached_kb: g("Cached"),
            swap_total_kb: g("SwapTotal"),
            swap_used_kb: g("SwapTotal").saturating_sub(g("SwapFree")),
            disks,
            nets,
            temps,
            gpu,
            procs,
            procs_total,
            containers,
        };
        self.prev_cpu = cpu;
        self.prev_at = Some(now);
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Sample {
            t,
            snap,
            ext: Some(ext),
        }
    }
}

pub fn discovery_info() -> Info {
    let name = std::fs::read_to_string("/etc/hostname")
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| run("hostname", &[]).map(|s| s.trim().to_string()))
        .unwrap_or_else(|| "unknown".into());
    let os = read("/etc/os-release")
        .lines()
        .find_map(|l| {
            l.strip_prefix("PRETTY_NAME=")
                .map(|v| v.trim_matches('"').to_string())
        })
        .unwrap_or_else(|| "Linux".into());
    let ssh_port = read("/etc/ssh/sshd_config")
        .lines()
        .find_map(|l| {
            let l = l.trim();
            l.strip_prefix("Port ")
                .and_then(|p| p.trim().parse::<u16>().ok())
        })
        .unwrap_or(22);
    let hostkey = ["ed25519", "ecdsa", "rsa"]
        .iter()
        .find_map(|k| b64::pubkey_fingerprint(&read(&format!("/etc/ssh/ssh_host_{k}_key.pub"))))
        .unwrap_or_default();
    Info {
        name,
        ssh_port,
        os,
        agent: env!("CARGO_PKG_VERSION").into(),
        hostkey,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_lines_and_percent() {
        let a = parse_cpu("cpu  100 0 100 800 0 0 0 0\ncpu0 50 0 50 400 0 0 0 0\ncpu1 50 0 50 400 0 0 0 0\nintr 1\n");
        assert_eq!(a.len(), 3);
        let b = parse_cpu(
            "cpu  200 0 200 900 0 0 0 0\ncpu0 100 0 100 450 0 0 0 0\ncpu1 100 0 100 450 0 0 0 0\n",
        );
        assert!((pct(a[0], b[0]) - 200.0 / 300.0 * 100.0).abs() < 1e-9);
        assert_eq!(pct(a[1], a[1]), 0.0);
    }

    #[test]
    fn proc_stat_with_spaces_in_name() {
        let l = "42 (my (odd) proc) S 1 42 42 0 -1 4194560 100 0 0 0 7 3 0 0 20 0 1 0 100 1000000 250 18446744073709551615";
        let (name, ticks, rss) = parse_proc_stat(l).unwrap();
        assert_eq!(name, "my (odd) proc");
        assert_eq!(ticks, 10);
        assert_eq!(rss, 250);
        assert!(parse_proc_stat("garbage").is_none());
    }

    #[test]
    fn df_parsing() {
        let d = parse_df("Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/sda1 1000 400 600 40% /\n/dev/sdb1 2000 1900 100 95% /data\n");
        assert_eq!(d.len(), 2);
        assert_eq!(d[1].mount, "/data");
        assert_eq!(d[1].used_pct, 95.0);
    }

    #[test]
    fn a_sample_has_the_expected_shape() {
        let mut c = Collector::new();
        let s = c.sample();
        assert!(s.ext.is_some());
        let s2 = c.sample();
        let json = serde_json::to_string(&s2).unwrap();
        assert!(serde_json::from_str::<Sample>(&json).is_ok());
    }
}
