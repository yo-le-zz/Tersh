//! SFTP helpers with progress reporting and resumable downloads/uploads.

use crate::SshError;
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::OpenFlags;
use std::path::Path;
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
pub async fn download(
    sftp: &SftpSession,
    remote: &str,
    local: &Path,
    mut progress: impl FnMut(u64, u64),
) -> Result<u64, SshError> {
    let total = sftp.metadata(remote).await.map_err(e)?.len();
    let existing = tokio::fs::metadata(local)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    let start = if existing > 0 && existing < total {
        existing
    } else {
        0
    };
    let mut src = sftp.open(remote).await.map_err(e)?;
    src.seek(std::io::SeekFrom::Start(start)).await.map_err(e)?;
    let mut dst = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(start > 0)
        .truncate(start == 0)
        .open(local)
        .await
        .map_err(e)?;
    let mut done = start;
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = src.read(&mut buf).await.map_err(e)?;
        if n == 0 {
            break;
        }
        dst.write_all(&buf[..n]).await.map_err(e)?;
        done += n as u64;
        progress(done, total);
    }
    dst.flush().await.map_err(e)?;
    Ok(done)
}

/// Uploads `local` to `remote`, resuming when a shorter remote file exists.
pub async fn upload(
    sftp: &SftpSession,
    local: &Path,
    remote: &str,
    mut progress: impl FnMut(u64, u64),
) -> Result<u64, SshError> {
    let total = tokio::fs::metadata(local).await.map_err(e)?.len();
    let existing = match sftp.metadata(remote).await {
        Ok(m) => m.len(),
        Err(_) => 0,
    };
    let start = if existing > 0 && existing < total {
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
    let mut dst = sftp.open_with_flags(remote, flags).await.map_err(e)?;
    dst.seek(std::io::SeekFrom::Start(start)).await.map_err(e)?;
    let mut done = start;
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = src.read(&mut buf).await.map_err(e)?;
        if n == 0 {
            break;
        }
        dst.write_all(&buf[..n]).await.map_err(e)?;
        done += n as u64;
        progress(done, total);
    }
    dst.shutdown().await.map_err(e)?;
    Ok(done)
}
