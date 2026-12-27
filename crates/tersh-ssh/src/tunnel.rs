//! Port forwarding through an SSH session: a local port (`-L`) or a SOCKS5
//! proxy (`-D`). Listeners are bound to 127.0.0.1 only.

use crate::{Session, SshError};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

const MAX_CLIENTS: usize = 64;

#[derive(Debug, Default)]
pub struct Stats {
    pub open: AtomicU64,
    pub total: AtomicU64,
    /// Bytes of finished connections.
    pub bytes: AtomicU64,
}

/// A running forward; dropping it closes the port and its connections.
pub struct Tunnel {
    pub port: u16,
    pub stats: Arc<Stats>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Tunnel {
    /// `target` is `Some((host, port))` for a fixed forward, `None` for SOCKS5.
    pub async fn start(
        session: Arc<Session>,
        listen: u16,
        target: Option<(String, u16)>,
    ) -> Result<Self, SshError> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, listen))
            .await
            .map_err(|e| SshError::Channel(format!("cannot listen on port {listen}: {e}")))?;
        let port = listener
            .local_addr()
            .map_err(|e| SshError::Channel(e.to_string()))?
            .port();
        let stats = Arc::new(Stats::default());
        let shared = stats.clone();
        let task = tokio::spawn(async move {
            let limit = Arc::new(Semaphore::new(MAX_CLIENTS));
            // Aborting this task drops the set, which closes every connection.
            let mut clients = tokio::task::JoinSet::new();
            loop {
                let Ok(permit) = limit.clone().acquire_owned().await else {
                    break;
                };
                let Ok((tcp, _)) = listener.accept().await else {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                };
                while clients.try_join_next().is_some() {}
                let (session, target, stats) = (session.clone(), target.clone(), shared.clone());
                clients.spawn(async move {
                    let _permit = permit;
                    stats.total.fetch_add(1, Ordering::Relaxed);
                    stats.open.fetch_add(1, Ordering::Relaxed);
                    // A failed connection concerns only its client, which sees it close.
                    if let Ok(n) = serve(&session, tcp, target).await {
                        stats.bytes.fetch_add(n, Ordering::Relaxed);
                    }
                    stats.open.fetch_sub(1, Ordering::Relaxed);
                });
            }
        });
        Ok(Self { port, stats, task })
    }
}

async fn serve(
    session: &Session,
    mut tcp: TcpStream,
    target: Option<(String, u16)>,
) -> std::io::Result<u64> {
    let socks = target.is_none();
    let (host, port) = match target {
        Some(t) => t,
        None => tokio::time::timeout(Duration::from_secs(10), socks_request(&mut tcp))
            .await
            .map_err(|_| std::io::Error::other("SOCKS handshake timed out"))??,
    };
    let mut channel = match session.direct(&host, port).await {
        Ok(c) => c,
        Err(e) => {
            if socks {
                tcp.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
            }
            return Err(std::io::Error::other(e.to_string()));
        }
    };
    if socks {
        tcp.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    }
    let (up, down) = tokio::io::copy_bidirectional(&mut tcp, &mut channel).await?;
    Ok(up + down)
}

/// SOCKS5 without authentication, CONNECT only.
async fn socks_request(tcp: &mut TcpStream) -> std::io::Result<(String, u16)> {
    let bad = || std::io::Error::other("unsupported SOCKS request");
    let mut head = [0u8; 2];
    tcp.read_exact(&mut head).await?;
    if head[0] != 5 {
        return Err(bad());
    }
    let mut methods = vec![0u8; usize::from(head[1])];
    tcp.read_exact(&mut methods).await?;
    if !methods.contains(&0) {
        tcp.write_all(&[5, 0xff]).await?;
        return Err(bad());
    }
    tcp.write_all(&[5, 0]).await?;
    let mut req = [0u8; 4];
    tcp.read_exact(&mut req).await?;
    if req[0] != 5 || req[1] != 1 {
        return Err(bad());
    }
    let host = match req[3] {
        1 => {
            let mut a = [0u8; 4];
            tcp.read_exact(&mut a).await?;
            Ipv4Addr::from(a).to_string()
        }
        4 => {
            let mut a = [0u8; 16];
            tcp.read_exact(&mut a).await?;
            Ipv6Addr::from(a).to_string()
        }
        3 => {
            let mut name = vec![0u8; usize::from(tcp.read_u8().await?)];
            tcp.read_exact(&mut name).await?;
            String::from_utf8(name).map_err(|_| bad())?
        }
        _ => return Err(bad()),
    };
    Ok((host, tcp.read_u16().await?))
}
