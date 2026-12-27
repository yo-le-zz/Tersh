//! LAN discovery of machines running `tersh-agent --discoverable`.
//!
//! One UDP datagram: the probe `TERSH-DISCOVER/1`, answered by a small JSON
//! document (name, SSH port, OS, agent version, SSH host key fingerprint).
//! Replies are only sent to private addresses and carry no secret. Discovery
//! is not authenticated: the announced fingerprint is a hint to compare, never
//! a reason to trust a host silently.

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const PORT: u16 = 47474;
pub const PROBE: &[u8] = b"TERSH-DISCOVER/1";
const MAX_REPLY: usize = 2048;
const MAX_DEVICES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Info {
    pub name: String,
    pub ssh_port: u16,
    pub os: String,
    pub agent: String,
    /// `SHA256:...` of the SSH host key, empty when unknown.
    pub hostkey: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub addr: IpAddr,
    pub info: Info,
}

impl Info {
    /// Everything here comes from an unauthenticated datagram: bound and clean it.
    pub fn tidy(&mut self) {
        let cut = |s: &mut String, max: usize| {
            *s = s.chars().filter(|c| !c.is_control()).take(max).collect();
        };
        cut(&mut self.name, 64);
        cut(&mut self.os, 64);
        cut(&mut self.agent, 32);
        cut(&mut self.hostkey, 100);
    }
}

/// Loopback, RFC 1918, link-local and IPv6 unique-local/link-local addresses.
pub fn is_private(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        IpAddr::V6(v) => {
            let s = v.segments()[0];
            v.is_loopback() || (s & 0xfe00) == 0xfc00 || (s & 0xffc0) == 0xfe80
        }
    }
}

/// Answers probes until `stop` is set. Blocking: run it on its own thread.
pub fn serve_on(sock: UdpSocket, info: Info, stop: Arc<AtomicBool>) -> std::io::Result<()> {
    sock.set_read_timeout(Some(Duration::from_millis(500)))?;
    let reply = serde_json::to_vec(&info).map_err(std::io::Error::other)?;
    let mut last: HashMap<IpAddr, Instant> = HashMap::new();
    let mut buf = [0u8; 64];
    while !stop.load(Ordering::Relaxed) {
        let Ok((n, src)) = sock.recv_from(&mut buf) else {
            continue;
        };
        if &buf[..n] != PROBE || !is_private(&src.ip()) {
            continue;
        }
        // One answer per second per requester: no amplification, no flooding.
        if last
            .get(&src.ip())
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            continue;
        }
        last.insert(src.ip(), Instant::now());
        if last.len() > 512 {
            last.retain(|_, t| t.elapsed() < Duration::from_secs(60));
        }
        // The requester may already be gone; nothing to do then.
        let _ = sock.send_to(&reply, src);
    }
    Ok(())
}

pub fn serve(info: Info, stop: Arc<AtomicBool>) -> std::io::Result<()> {
    serve_on(UdpSocket::bind(("0.0.0.0", PORT))?, info, stop)
}

/// Sends probes to `targets` and collects the answers for `wait`.
pub fn probe(targets: &[SocketAddr], wait: Duration) -> Vec<Device> {
    let Ok(sock) = UdpSocket::bind(("0.0.0.0", 0)) else {
        return Vec::new();
    };
    let _ = sock.set_broadcast(true);
    for t in targets {
        // Unreachable targets are normal on a sweep.
        let _ = sock.send_to(PROBE, t);
    }
    let end = Instant::now() + wait;
    let mut found: Vec<Device> = Vec::new();
    let mut buf = [0u8; MAX_REPLY];
    while Instant::now() < end {
        let _ = sock.set_read_timeout(Some(
            end.saturating_duration_since(Instant::now())
                .max(Duration::from_millis(10)),
        ));
        let Ok((n, src)) = sock.recv_from(&mut buf) else {
            continue;
        };
        if !is_private(&src.ip()) {
            continue;
        }
        if let Ok(mut info) = serde_json::from_slice::<Info>(&buf[..n]) {
            info.tidy();
            if found.len() < MAX_DEVICES && !found.iter().any(|d| d.addr == src.ip()) {
                found.push(Device {
                    addr: src.ip(),
                    info,
                });
            }
        }
    }
    found
}

pub fn broadcast_targets() -> Vec<SocketAddr> {
    vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::BROADCAST), PORT)]
}

/// All host addresses of an IPv4 `a.b.c.d/N` network (N between 22 and 30).
pub fn sweep_targets(cidr: &str) -> Result<Vec<SocketAddr>> {
    let bad = || Error::Invalid("expected a network like 192.168.1.0/24 (prefix 22 to 30)".into());
    let (ip, bits) = cidr.trim().split_once('/').ok_or_else(bad)?;
    let ip: Ipv4Addr = ip.parse().map_err(|_| bad())?;
    let bits: u32 = bits.parse().map_err(|_| bad())?;
    if !(22..=30).contains(&bits) || !is_private(&IpAddr::V4(ip)) {
        return Err(Error::Invalid(
            "only private networks with a prefix between 22 and 30 can be swept".into(),
        ));
    }
    let mask = u32::MAX << (32 - bits);
    let base = u32::from(ip) & mask;
    let size = 1u32 << (32 - bits);
    Ok((1..size - 1)
        .map(|i| SocketAddr::new(IpAddr::V4(Ipv4Addr::from(base + i)), PORT))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> Info {
        Info {
            name: "box".into(),
            ssh_port: 2222,
            os: "Linux".into(),
            agent: "1.0.1".into(),
            hostkey: "SHA256:abc".into(),
        }
    }

    #[test]
    fn private_ranges() {
        for ip in [
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.5",
            "127.0.0.1",
            "169.254.1.1",
            "::1",
            "fe80::1",
            "fd00::1",
        ] {
            assert!(is_private(&ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "172.32.0.1", "2001:4860:4860::8888"] {
            assert!(!is_private(&ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn probe_finds_a_serving_agent() {
        let sock = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let addr = sock.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        let h = std::thread::spawn(move || serve_on(sock, info(), s2));
        let found = probe(&[addr], Duration::from_millis(800));
        stop.store(true, Ordering::Relaxed);
        h.join().unwrap().unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].info, info());
    }

    #[test]
    fn garbage_is_ignored() {
        let sock = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let addr = sock.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        let h = std::thread::spawn(move || serve_on(sock, info(), s2));
        let c = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        c.send_to(b"hello", addr).unwrap();
        c.set_read_timeout(Some(Duration::from_millis(600)))
            .unwrap();
        let mut b = [0u8; 16];
        assert!(
            c.recv_from(&mut b).is_err(),
            "no answer to an unknown payload"
        );
        stop.store(true, Ordering::Relaxed);
        h.join().unwrap().unwrap();
    }

    #[test]
    fn sweep_validation() {
        assert_eq!(sweep_targets("192.168.1.0/24").unwrap().len(), 254);
        assert_eq!(sweep_targets("10.0.0.0/30").unwrap().len(), 2);
        assert!(sweep_targets("192.168.1.0/16").is_err());
        assert!(sweep_targets("8.8.8.0/24").is_err());
        assert!(sweep_targets("nope").is_err());
    }
}
