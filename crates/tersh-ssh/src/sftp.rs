//! SFTP helpers with progress reporting and resumable downloads/uploads.

use crate::SshError;
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::OpenFlags;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

const CHUNK: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    /// Permission string such as `rwxr-xr-x`.
    pub perms: String,
}

fn e<T: std::fmt::Display>(x: T) -> SshError {
    SshError::Sftp(x.to_string())
}

pub async fn list(sftp: &SftpSession, dir: &str) -> Result<Vec<RemoteEntry>, SshError> {
    let mut out: Vec<RemoteEntry> = sftp
        .read_dir(dir)
        .await
        .map_err(e)?
        .map(|d| RemoteEntry {
            name: d.file_name().to_string(),
            is_dir: d.file_type().is_dir(),
            size: d.metadata().len(),
            perms: d.metadata().permissions().to_string(),
        })
        .filter(|x| x.name != "." && x.name != "..")
        .take(MAX_LISTED)
        .collect();
    out.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

/// Reads at most `max` bytes of a remote file.
pub async fn read_bytes(sftp: &SftpSession, path: &str, max: u64) -> Result<Vec<u8>, SshError> {
    let f = sftp.open(path).await.map_err(e)?;
    let mut buf = Vec::new();
    f.take(max).read_to_end(&mut buf).await.map_err(e)?;
    Ok(buf)
}

/// Creates or replaces a remote file with `data`.
pub async fn write_bytes(sftp: &SftpSession, path: &str, data: &[u8]) -> Result<(), SshError> {
    let mut f = sftp
        .open_with_flags(
            path,
            OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE,
        )
        .await
        .map_err(e)?;
    f.write_all(data).await.map_err(e)?;
    f.shutdown().await.map_err(e)?;
    Ok(())
}

pub async fn mkdir(sftp: &SftpSession, path: &str) -> Result<(), SshError> {
    sftp.create_dir(path).await.map_err(e)
}
pub async fn remove_file(sftp: &SftpSession, path: &str) -> Result<(), SshError> {
    sftp.remove_file(path).await.map_err(e)
}
pub async fn remove_dir(sftp: &SftpSession, path: &str) -> Result<(), SshError> {
    sftp.remove_dir(path).await.map_err(e)
}
pub async fn rename(sftp: &SftpSession, from: &str, to: &str) -> Result<(), SshError> {
    sftp.rename(from, to).await.map_err(e)
}

/// Downloads `remote` to `local`. If `local` already exists and is smaller
/// than the remote file, the transfer resumes from its current size.
/// `progress(done, total)` is called after each chunk.
/// Entries shown for one folder.
const MAX_LISTED: usize = 100_000;
const PART_EXT: &str = ".tersh-part";
const META_EXT: &str = ".tersh-part.meta";

/// Names of leftovers of interrupted transfers: never transferred as data.
pub fn is_partial_name(name: &str) -> bool {
    name.ends_with(PART_EXT) || name.ends_with(META_EXT)
}

fn unix_secs(t: std::io::Result<std::time::SystemTime>) -> u64 {
    t.ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// A partial transfer is only resumed when the source still has the size and
/// modification time recorded when it started: resuming against a changed
/// source would silently produce a corrupted file.
fn fingerprint(size: u64, mtime: u64) -> String {
    format!("{size}:{mtime}")
}

fn cancelled() -> SshError {
    SshError::Sftp("cancelled".into())
}

fn with_suffix(p: &Path, suffix: &str) -> std::path::PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(suffix);
    std::path::PathBuf::from(s)
}

/// Downloads `remote` to `local` through `<local>.tersh-part`, renamed on success.
/// An interrupted transfer resumes from its partial file when the remote file is unchanged.
pub async fn download_c(
    sftp: &SftpSession,
    remote: &str,
    local: &Path,
    cancel: &std::sync::atomic::AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> Result<u64, SshError> {
    use std::sync::atomic::Ordering;
    let meta = sftp.metadata(remote).await.map_err(e)?;
    let total = meta.len();
    let fp = fingerprint(total, unix_secs(meta.modified()));
    let (part, metaf) = (with_suffix(local, PART_EXT), with_suffix(local, META_EXT));
    let existing = tokio::fs::metadata(&part)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    let same = tokio::fs::read_to_string(&metaf)
        .await
        .map(|s| s == fp)
        .unwrap_or(false);
    let start = if same && existing > 0 && existing < total {
        existing
    } else {
        0
    };
    // Open the source first: a file we cannot read must leave nothing behind.
    let mut src = sftp.open(remote).await.map_err(e)?;
    src.seek(std::io::SeekFrom::Start(start)).await.map_err(e)?;
    tokio::fs::write(&metaf, &fp).await.map_err(e)?;
    let mut dst = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(start > 0)
        .truncate(start == 0)
        .open(&part)
        .await
        .map_err(e)?;
    let mut done = start;
    let mut buf = vec![0u8; CHUNK];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(cancelled());
        }
        let n = src.read(&mut buf).await.map_err(e)?;
        if n == 0 {
            break;
        }
        dst.write_all(&buf[..n]).await.map_err(e)?;
        throttle(n).await;
        done += n as u64;
        progress(done, total);
    }
    dst.flush().await.map_err(e)?;
    drop(dst);
    if done != total {
        let _ = tokio::fs::remove_file(&part).await;
        let _ = tokio::fs::remove_file(&metaf).await;
        return Err(SshError::Sftp(format!("size mismatch: got {done} bytes, expected {total} (the file changed during the transfer)")));
    }
    // Windows cannot rename over an existing file.
    let _ = tokio::fs::remove_file(local).await;
    tokio::fs::rename(&part, local).await.map_err(e)?;
    let _ = tokio::fs::remove_file(&metaf).await;
    Ok(done)
}

pub async fn download(
    sftp: &SftpSession,
    remote: &str,
    local: &Path,
    progress: impl FnMut(u64, u64),
) -> Result<u64, SshError> {
    download_c(
        sftp,
        remote,
        local,
        &std::sync::atomic::AtomicBool::new(false),
        progress,
    )
    .await
}

/// Uploads `local` to `remote` through `<remote>.tersh-part`, renamed on success.
/// An interrupted upload resumes when the local file is unchanged.
pub async fn upload_c(
    sftp: &SftpSession,
    local: &Path,
    remote: &str,
    cancel: &std::sync::atomic::AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> Result<u64, SshError> {
    use std::sync::atomic::Ordering;
    let meta = tokio::fs::metadata(local).await.map_err(e)?;
    let total = meta.len();
    let fp = fingerprint(total, unix_secs(meta.modified()));
    let (part, metaf) = (format!("{remote}{PART_EXT}"), format!("{remote}{META_EXT}"));
    let existing = sftp
        .metadata(part.as_str())
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    let same = read_bytes(sftp, &metaf, 256)
        .await
        .map(|b| b == fp.as_bytes())
        .unwrap_or(false);
    let start = if same && existing > 0 && existing < total {
        existing
    } else {
        0
    };
    let mut src = tokio::fs::File::open(local).await.map_err(e)?;
    src.seek(std::io::SeekFrom::Start(start)).await.map_err(e)?;
    let flags = if start > 0 {
        OpenFlags::WRITE
    } else {
        OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE
    };
    let mut dst = sftp
        .open_with_flags(part.as_str(), flags)
        .await
        .map_err(e)?;
    dst.seek(std::io::SeekFrom::Start(start)).await.map_err(e)?;
    write_bytes(sftp, &metaf, fp.as_bytes()).await?;
    let mut done = start;
    let mut buf = vec![0u8; CHUNK];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(cancelled());
        }
        let n = src.read(&mut buf).await.map_err(e)?;
        if n == 0 {
            break;
        }
        dst.write_all(&buf[..n]).await.map_err(e)?;
        throttle(n).await;
        done += n as u64;
        progress(done, total);
    }
    dst.shutdown().await.map_err(e)?;
    if done != total {
        let _ = sftp.remove_file(part.as_str()).await;
        return Err(SshError::Sftp(format!("size mismatch: sent {done} bytes, expected {total} (the file changed during the transfer)")));
    }
    // SFTP rename does not overwrite: remove an existing target first.
    if sftp.try_exists(remote).await.unwrap_or(false) {
        sftp.remove_file(remote).await.map_err(e)?;
    }
    sftp.rename(part.as_str(), remote).await.map_err(e)?;
    let _ = sftp.remove_file(metaf.as_str()).await;
    Ok(done)
}

pub async fn upload(
    sftp: &SftpSession,
    local: &Path,
    remote: &str,
    progress: impl FnMut(u64, u64),
) -> Result<u64, SshError> {
    upload_c(
        sftp,
        local,
        remote,
        &std::sync::atomic::AtomicBool::new(false),
        progress,
    )
    .await
}

static RATE: AtomicU64 = AtomicU64::new(0);
static NEXT_SLOT: std::sync::Mutex<Option<tokio::time::Instant>> = std::sync::Mutex::new(None);

/// Caps the total speed of all transfers, in bytes per second (0: no limit).
pub fn set_rate_limit(bytes_per_sec: u64) {
    RATE.store(bytes_per_sec, Ordering::Relaxed);
}

/// Reserves the time slot these bytes are worth and waits for it.
async fn throttle(bytes: usize) {
    let rate = RATE.load(Ordering::Relaxed);
    if rate == 0 {
        return;
    }
    let until = {
        let Ok(mut slot) = NEXT_SLOT.lock() else {
            return;
        };
        let now = tokio::time::Instant::now();
        let start = slot.map_or(now, |t| t.max(now));
        let until = start + std::time::Duration::from_secs_f64(bytes as f64 / rate as f64);
        *slot = Some(until);
        until
    };
    tokio::time::sleep_until(until).await;
}
