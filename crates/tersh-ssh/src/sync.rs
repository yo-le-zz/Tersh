//! One-way folder synchronisation over SFTP, optionally deleting what the
//! source no longer has (mirror) and verifying copies with SHA-256.

use crate::sftp;
use crate::transfer::{excluded, safe_component};
use crate::{Session, SshError};
use russh_sftp::client::SftpSession;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;
use tersh_core::syncplan::{plan, Meta, Plan};

const MAX_FILES: usize = 100_000;

pub type Listing = BTreeMap<String, Meta>;

#[derive(Debug, Clone)]
pub struct Job {
    pub local: PathBuf,
    pub remote: String,
    /// Local to remote when true, remote to local otherwise.
    pub push: bool,
    pub excludes: Vec<String>,
}

fn e(x: impl std::fmt::Display) -> SshError {
    SshError::Channel(x.to_string())
}

fn scan_local(job: &Job) -> Result<Listing, SshError> {
    let mut out = Listing::new();
    let mut dirs = vec![(job.local.clone(), String::new())];
    while let Some((dir, rel)) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).map_err(e)? {
            let entry = entry.map_err(e)?;
            let Ok(name) = entry.file_name().into_string() else {
                return Err(e("a local file name is not valid UTF-8"));
            };
            let meta = entry.metadata().map_err(e)?;
            if excluded(&job.excludes, &name, meta.is_dir()) {
                continue;
            }
            let child = format!("{rel}{name}");
            if meta.is_dir() {
                dirs.push((entry.path(), format!("{child}/")));
            } else if meta.is_file() {
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                out.insert(
                    child,
                    Meta {
                        size: meta.len(),
                        mtime,
                    },
                );
                if out.len() > MAX_FILES {
                    return Err(e("too many files"));
                }
            }
        }
    }
    Ok(out)
}

async fn scan_remote(f: &SftpSession, job: &Job) -> Result<Listing, SshError> {
    let mut out = Listing::new();
    let mut dirs = vec![String::new()];
    while let Some(rel) = dirs.pop() {
        let dir = format!("{}/{rel}", job.remote.trim_end_matches('/'));
        for entry in f.read_dir(dir).await.map_err(e)? {
            let name = entry.file_name().to_string();
            if name == "." || name == ".." {
                continue;
            }
            let kind = entry.file_type();
            if excluded(&job.excludes, &name, kind.is_dir()) || kind.is_symlink() {
                continue;
            }
            // A name that would escape the folder stops everything: a mirror
            // must never act on a partial picture.
            if !safe_component(&name) {
                return Err(e(format!("unsafe remote file name {name:?}")));
            }
            let child = format!("{rel}{name}");
            if kind.is_dir() {
                dirs.push(format!("{child}/"));
            } else if kind.is_file() {
                let m = entry.metadata();
                out.insert(
                    child,
                    Meta {
                        size: m.len(),
                        mtime: u64::from(m.mtime.unwrap_or(0)),
                    },
                );
                if out.len() > MAX_FILES {
                    return Err(e("too many files"));
                }
            }
        }
    }
    Ok(out)
}

/// Compares both sides without changing anything.
pub async fn compare(f: &SftpSession, job: &Job) -> Result<Plan, SshError> {
    let (source, dest) = if job.push {
        let source = scan_local(job)?;
        let dest = if f.try_exists(&job.remote).await.map_err(e)? {
            scan_remote(f, job).await?
        } else {
            Listing::new()
        };
        (source, dest)
    } else {
        let source = scan_remote(f, job).await?;
        let dest = if job.local.exists() {
            scan_local(job)?
        } else {
            Listing::new()
        };
        (source, dest)
    };
    Ok(plan(&source, &dest))
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub copied: usize,
    pub deleted: usize,
    pub verified: usize,
    pub errors: Vec<String>,
}

async fn remote_parents(f: &SftpSession, root: &str, rel: &str) {
    let mut dir = root.trim_end_matches('/').to_string();
    // Errors show up when the file itself is written.
    let _ = sftp::mkdir(f, &dir).await;
    let parts: Vec<&str> = rel.split('/').collect();
    for part in &parts[..parts.len().saturating_sub(1)] {
        dir = format!("{dir}/{part}");
        let _ = sftp::mkdir(f, &dir).await;
    }
}

async fn remote_sha256(session: &Session, path: &str) -> Result<String, SshError> {
    let cmd = format!("sha256sum -- {}", tersh_core::admin::shell_quote(path));
    let out = session.exec(&cmd, 300).await?;
    out.stdout
        .split_whitespace()
        .next()
        .map(|h| h.trim_start_matches('\\').to_string())
        .filter(|h| h.len() == 64)
        .ok_or_else(|| e("sha256sum is not available on the server"))
}

/// Applies `plan`. With `mirror`, extra files are deleted, but only when every
/// copy succeeded and the source is not empty.
pub async fn apply(
    session: &Session,
    f: &SftpSession,
    job: &Job,
    plan: &Plan,
    mirror: bool,
    verify: bool,
    cancel: &AtomicBool,
) -> Outcome {
    let mut out = Outcome::default();
    let root = job.remote.trim_end_matches('/');
    for rel in plan.new.iter().chain(&plan.changed) {
        if cancel.load(Ordering::Relaxed) {
            out.errors.push("cancelled".into());
            return out;
        }
        let local = job.local.join(Path::new(rel));
        let remote = format!("{root}/{rel}");
        let copy = async {
            if job.push {
                remote_parents(f, root, rel).await;
                sftp::upload_c(f, &local, &remote, cancel, |_, _| {}).await?;
            } else {
                if let Some(p) = local.parent() {
                    std::fs::create_dir_all(p).map_err(e)?;
                }
                sftp::download_c(f, &remote, &local, cancel, |_, _| {}).await?;
            }
            if verify {
                let data = std::fs::read(&local).map_err(e)?;
                if tersh_core::repo::sha256_hex(&data) != remote_sha256(session, &remote).await? {
                    return Err(e("checksum mismatch"));
                }
            }
            Ok::<_, SshError>(())
        };
        match copy.await {
            Ok(()) => {
                out.copied += 1;
                out.verified += usize::from(verify);
            }
            Err(err) => out.errors.push(format!("{rel}: {err}")),
        }
    }
    let source_is_empty = plan.same + plan.new.len() + plan.changed.len() == 0;
    if mirror && !plan.extra.is_empty() {
        if !out.errors.is_empty() || source_is_empty {
            out.errors
                .push("nothing deleted: the copy failed or the source is empty".into());
            return out;
        }
        for rel in &plan.extra {
            let done = if job.push {
                f.remove_file(format!("{root}/{rel}")).await.map_err(e)
            } else {
                std::fs::remove_file(job.local.join(Path::new(rel))).map_err(e)
            };
            match done {
                Ok(()) => out.deleted += 1,
                Err(err) => out.errors.push(format!("{rel}: {err}")),
            }
        }
    }
    out
}
