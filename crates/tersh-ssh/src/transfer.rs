//! Whole-folder transfers over SFTP.
//!
//! Built to survive hostile and huge trees: iterative walks (no recursion),
//! a depth limit, symlinks and special files are never followed, remote names
//! are validated before they become local paths, one failing file never stops
//! the others, transfers can be cancelled, and the number of parallel files is bounded.

use crate::sftp;
use crate::SshError;
use russh_sftp::client::SftpSession;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::task::JoinSet;

pub const MAX_DEPTH: usize = 64;
pub const MAX_ENTRIES_PER_DIR: usize = 200_000;
pub const MAX_ERRORS: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Overwrite {
    /// Replace everything.
    Always,
    /// Keep any file that already exists.
    SkipExisting,
    /// Skip files that exist with the same size, replace the others.
    IfSizeDiffers,
}

#[derive(Clone, Debug)]
pub struct TreeOptions {
    /// Names to leave out: `*.log`, `node_modules/` (trailing slash: folders only), `?`/`*` wildcards on the file name.
    pub excludes: Vec<String>,
    pub overwrite: Overwrite,
    pub concurrency: usize,
    /// Only count what would be transferred.
    pub dry_run: bool,
}

impl Default for TreeOptions {
    fn default() -> Self {
        Self {
            excludes: Vec::new(),
            overwrite: Overwrite::IfSizeDiffers,
            concurrency: 4,
            dry_run: false,
        }
    }
}

#[derive(Default, Debug, Clone)]
pub struct TreeReport {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub skipped: u64,
    pub symlinks_skipped: u64,
    pub error_count: u64,
    /// First `MAX_ERRORS` messages.
    pub errors: Vec<String>,
    pub cancelled: bool,
}

#[derive(Default, Debug, Clone)]
pub struct TreeProgress {
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current: String,
    pub errors: u64,
}

pub type ProgressFn = Arc<dyn Fn(&TreeProgress) + Send + Sync>;

/// `*` (any run) and `?` (one character) matching.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut pi, mut ti, mut star, mut mark) = (0, 0, None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn excluded(excludes: &[String], name: &str, is_dir: bool) -> bool {
    excludes.iter().any(|pat| match pat.strip_suffix('/') {
        Some(dir_pat) => is_dir && glob_match(dir_pat, name),
        None => glob_match(pat, name),
    })
}

/// A remote file name may become a local path component only when it cannot
/// escape the destination or mean something special on any platform.
pub fn safe_component(name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." || name.len() > 255 {
        return false;
    }
    if name
        .chars()
        .any(|c| c.is_control() || c == '/' || c == '\\')
    {
        return false;
    }
    if cfg!(windows) {
        if name.chars().any(|c| "<>:\"|?*".contains(c))
            || name.ends_with('.')
            || name.ends_with(' ')
        {
            return false;
        }
        let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
        let reserved = ["CON", "PRN", "AUX", "NUL"];
        let is_dev = |p: &str| {
            stem.strip_prefix(p)
                .is_some_and(|d| d.len() == 1 && d.chars().all(|c| c.is_ascii_digit() && c != '0'))
        };
        if reserved.contains(&stem.as_str()) || is_dev("COM") || is_dev("LPT") {
            return false;
        }
    }
    true
}

fn rjoin(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

struct Agg {
    files_done: u64,
    files_total: u64,
    bytes_done: u64,
    bytes_total: u64,
    current: String,
    ok_files: u64,
    ok_bytes: u64,
    skipped: u64,
    error_count: u64,
    errors: Vec<String>,
}

impl Agg {
    fn snapshot(&self) -> TreeProgress {
        TreeProgress {
            files_done: self.files_done,
            files_total: self.files_total,
            bytes_done: self.bytes_done,
            bytes_total: self.bytes_total,
            current: self.current.clone(),
            errors: self.error_count,
        }
    }

    fn error(&mut self, msg: String) {
        self.error_count += 1;
        if self.errors.len() < MAX_ERRORS {
            self.errors.push(msg);
        }
    }
}

type Shared = Arc<Mutex<Agg>>;

fn lock(a: &Shared) -> std::sync::MutexGuard<'_, Agg> {
    // A poisoned lock only means another task panicked; the counters are still usable.
    a.lock().unwrap_or_else(|p| p.into_inner())
}

pub struct UploadPlan {
    pub dirs: Vec<String>,
    pub files: Vec<(PathBuf, String, u64)>,
    pub skipped: u64,
    pub symlinks: u64,
    pub errors: Vec<String>,
}

/// Walks a local folder (blocking; run it on a blocking thread).
pub fn scan_local(
    root: &Path,
    remote_root: &str,
    opts: &TreeOptions,
    cancel: &AtomicBool,
) -> UploadPlan {
    let mut plan = UploadPlan {
        dirs: vec![remote_root.to_string()],
        files: Vec::new(),
        skipped: 0,
        symlinks: 0,
        errors: Vec::new(),
    };
    let mut stack: Vec<(PathBuf, String, usize)> =
        vec![(root.to_path_buf(), remote_root.to_string(), 0)];
    while let Some((dir, rdir, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if depth >= MAX_DEPTH {
            plan.errors.push(format!(
                "{}: folder nesting is deeper than {MAX_DEPTH}, skipped",
                dir.display()
            ));
            continue;
        }
        let rd = match std::fs::read_dir(&dir) {
            Ok(r) => r,
            Err(err) => {
                plan.errors.push(format!("{}: {err}", dir.display()));
                continue;
            }
        };
        let mut entries: Vec<_> = rd.flatten().take(MAX_ENTRIES_PER_DIR).collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = match e.file_name().to_str() {
                Some(n) => n.to_string(),
                None => {
                    plan.errors.push(format!(
                        "{}: name is not valid UTF-8, skipped",
                        e.path().display()
                    ));
                    continue;
                }
            };
            if sftp::is_partial_name(&name) {
                continue;
            }
            let Ok(ft) = e.file_type() else {
                plan.errors
                    .push(format!("{}: cannot read its type", e.path().display()));
                continue;
            };
            if ft.is_symlink() {
                plan.symlinks += 1;
                continue;
            }
            if excluded(&opts.excludes, &name, ft.is_dir()) {
                plan.skipped += 1;
                continue;
            }
            let target = rjoin(&rdir, &name);
            if ft.is_dir() {
                plan.dirs.push(target.clone());
                stack.push((e.path(), target, depth + 1));
            } else if ft.is_file() {
                match e.metadata() {
                    Ok(m) => plan.files.push((e.path(), target, m.len())),
                    Err(err) => plan.errors.push(format!("{}: {err}", e.path().display())),
                }
            } else {
                plan.skipped += 1; // socket, device, fifo...
            }
        }
    }
    plan
}

pub struct DownloadPlan {
    pub dirs: Vec<PathBuf>,
    pub files: Vec<(String, PathBuf, u64)>,
    pub skipped: u64,
    pub symlinks: u64,
    pub errors: Vec<String>,
}

pub async fn scan_remote(
    sftp: &SftpSession,
    remote_root: &str,
    local_root: &Path,
    opts: &TreeOptions,
    cancel: &AtomicBool,
) -> DownloadPlan {
    let mut plan = DownloadPlan {
        dirs: vec![local_root.to_path_buf()],
        files: Vec::new(),
        skipped: 0,
        symlinks: 0,
        errors: Vec::new(),
    };
    let mut stack: Vec<(String, PathBuf, usize)> =
        vec![(remote_root.to_string(), local_root.to_path_buf(), 0)];
    while let Some((rdir, ldir, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if depth >= MAX_DEPTH {
            plan.errors.push(format!(
                "{rdir}: folder nesting is deeper than {MAX_DEPTH}, skipped"
            ));
            continue;
        }
        let rd = match sftp.read_dir(rdir.as_str()).await {
            Ok(r) => r,
            Err(err) => {
                plan.errors.push(format!("{rdir}: {err}"));
                continue;
            }
        };
        for d in rd.take(MAX_ENTRIES_PER_DIR) {
            let name = d.file_name().to_string();
            if name == "." || name == ".." || sftp::is_partial_name(&name) {
                continue;
            }
            if !safe_component(&name) {
                plan.errors.push(format!(
                    "{}: unsafe or unsupported file name, skipped",
                    rjoin(&rdir, &name.escape_debug().to_string())
                ));
                continue;
            }
            let ft = d.file_type();
            if ft.is_symlink() {
                plan.symlinks += 1;
                continue;
            }
            if excluded(&opts.excludes, &name, ft.is_dir()) {
                plan.skipped += 1;
                continue;
            }
            let (rpath, lpath) = (rjoin(&rdir, &name), ldir.join(&name));
            if ft.is_dir() {
                plan.dirs.push(lpath.clone());
                stack.push((rpath, lpath, depth + 1));
            } else if ft.is_file() {
                plan.files.push((rpath, lpath, d.metadata().len()));
            } else {
                plan.skipped += 1;
            }
        }
    }
    plan
}

async fn run_pool<T, F, Fut>(items: Vec<T>, concurrency: usize, cancel: &AtomicBool, f: F)
where
    T: Send + 'static,
    F: Fn(T) -> Fut,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let mut set = JoinSet::new();
    let mut it = items.into_iter();
    loop {
        while set.len() < concurrency.clamp(1, 16) && !cancel.load(Ordering::Relaxed) {
            match it.next() {
                Some(x) => {
                    set.spawn(f(x));
                }
                None => break,
            }
        }
        if set.join_next().await.is_none() {
            break;
        }
    }
}

fn finish(
    agg: &Shared,
    plan_skipped: u64,
    symlinks: u64,
    dirs: u64,
    cancelled: bool,
) -> TreeReport {
    let a = lock(agg);
    TreeReport {
        files: a.ok_files,
        dirs,
        bytes: a.ok_bytes,
        skipped: plan_skipped + a.skipped,
        symlinks_skipped: symlinks,
        error_count: a.error_count,
        errors: a.errors.clone(),
        cancelled,
    }
}

fn new_agg(files: u64, bytes: u64, errors: Vec<String>) -> Shared {
    let n = errors.len() as u64;
    Arc::new(Mutex::new(Agg {
        files_done: 0,
        files_total: files,
        bytes_done: 0,
        bytes_total: bytes,
        current: String::new(),
        ok_files: 0,
        ok_bytes: 0,
        skipped: 0,
        error_count: n,
        errors: errors.into_iter().take(MAX_ERRORS).collect(),
    }))
}

async fn ensure_remote_dir(sftp: &SftpSession, path: &str) -> Result<(), String> {
    if sftp
        .metadata(path)
        .await
        .is_ok_and(|m| m.file_type().is_dir())
    {
        return Ok(());
    }
    match sftp.create_dir(path).await {
        Ok(()) => Ok(()),
        // Another task or a previous run may have created it in the meantime.
        Err(err) => {
            if sftp
                .metadata(path)
                .await
                .is_ok_and(|m| m.file_type().is_dir())
            {
                Ok(())
            } else {
                Err(format!("{path}: {err}"))
            }
        }
    }
}

/// Uploads the folder `local` as `remote_root` (created when missing).
pub async fn upload_tree(
    sftp: Arc<SftpSession>,
    local: &Path,
    remote_root: &str,
    opts: &TreeOptions,
    progress: ProgressFn,
    cancel: Arc<AtomicBool>,
) -> Result<TreeReport, SshError> {
    if !local.is_dir() {
        return Err(SshError::Sftp(format!(
            "{} is not a folder",
            local.display()
        )));
    }
    let (root, rroot, o, c) = (
        local.to_path_buf(),
        remote_root.to_string(),
        opts.clone(),
        cancel.clone(),
    );
    let plan = tokio::task::spawn_blocking(move || scan_local(&root, &rroot, &o, &c))
        .await
        .map_err(|e| SshError::Sftp(e.to_string()))?;
    let total_bytes: u64 = plan.files.iter().map(|f| f.2).sum();
    let ndirs = plan.dirs.len() as u64;
    let agg = new_agg(plan.files.len() as u64, total_bytes, plan.errors);
    progress(&lock(&agg).snapshot());
    if opts.dry_run {
        let mut r = finish(
            &agg,
            plan.skipped,
            plan.symlinks,
            ndirs,
            cancel.load(Ordering::Relaxed),
        );
        r.files = plan.files.len() as u64;
        r.bytes = total_bytes;
        return Ok(r);
    }
    for d in &plan.dirs {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if let Err(msg) = ensure_remote_dir(&sftp, d).await {
            lock(&agg).error(msg);
        }
    }
    let (policy, prog) = (opts.overwrite, progress.clone());
    run_pool(
        plan.files,
        opts.concurrency,
        &cancel,
        |(lpath, rpath, size)| {
            let (sftp, agg, prog, cancel) =
                (sftp.clone(), agg.clone(), prog.clone(), cancel.clone());
            async move {
                lock(&agg).current = rpath.clone();
                let existing = sftp
                    .metadata(rpath.as_str())
                    .await
                    .ok()
                    .filter(|m| m.file_type().is_file())
                    .map(|m| m.len());
                let skip = match (policy, existing) {
                    (Overwrite::SkipExisting, Some(_)) => true,
                    (Overwrite::IfSizeDiffers, Some(n)) => n == size,
                    _ => false,
                };
                if skip {
                    let mut a = lock(&agg);
                    a.skipped += 1;
                    a.files_done += 1;
                    a.bytes_done += size;
                    prog(&a.snapshot());
                    return;
                }
                let last = Mutex::new(0u64);
                let res = sftp::upload_c(&sftp, &lpath, &rpath, &cancel, |done, _| {
                    let mut l = last.lock().unwrap_or_else(|p| p.into_inner());
                    let delta = done.saturating_sub(*l);
                    *l = done;
                    let mut a = lock(&agg);
                    a.bytes_done += delta;
                    prog(&a.snapshot());
                })
                .await;
                let mut a = lock(&agg);
                a.files_done += 1;
                match res {
                    Ok(n) => {
                        a.ok_files += 1;
                        a.ok_bytes += n;
                    }
                    Err(err) if err.to_string().contains("cancelled") => {}
                    Err(err) => a.error(format!("{rpath}: {err}")),
                }
                prog(&a.snapshot());
            }
        },
    )
    .await;
    Ok(finish(
        &agg,
        plan.skipped,
        plan.symlinks,
        ndirs,
        cancel.load(Ordering::Relaxed),
    ))
}

/// Downloads the remote folder `remote_root` into `local_root` (created when missing).
pub async fn download_tree(
    sftp: Arc<SftpSession>,
    remote_root: &str,
    local_root: &Path,
    opts: &TreeOptions,
    progress: ProgressFn,
    cancel: Arc<AtomicBool>,
) -> Result<TreeReport, SshError> {
    let meta = sftp
        .metadata(remote_root)
        .await
        .map_err(|e| SshError::Sftp(format!("{remote_root}: {e}")))?;
    if !meta.file_type().is_dir() {
        return Err(SshError::Sftp(format!("{remote_root} is not a folder")));
    }
    let plan = scan_remote(&sftp, remote_root, local_root, opts, &cancel).await;
    let total_bytes: u64 = plan.files.iter().map(|f| f.2).sum();
    let ndirs = plan.dirs.len() as u64;
    let agg = new_agg(plan.files.len() as u64, total_bytes, plan.errors);
    progress(&lock(&agg).snapshot());
    if opts.dry_run {
        let mut r = finish(
            &agg,
            plan.skipped,
            plan.symlinks,
            ndirs,
            cancel.load(Ordering::Relaxed),
        );
        r.files = plan.files.len() as u64;
        r.bytes = total_bytes;
        return Ok(r);
    }
    for d in &plan.dirs {
        if let Err(err) = tokio::fs::create_dir_all(d).await {
            lock(&agg).error(format!("{}: {err}", d.display()));
        }
    }
    let (policy, prog) = (opts.overwrite, progress.clone());
    run_pool(
        plan.files,
        opts.concurrency,
        &cancel,
        |(rpath, lpath, size)| {
            let (sftp, agg, prog, cancel) =
                (sftp.clone(), agg.clone(), prog.clone(), cancel.clone());
            async move {
                lock(&agg).current = rpath.clone();
                let existing = tokio::fs::metadata(&lpath)
                    .await
                    .ok()
                    .filter(|m| m.is_file())
                    .map(|m| m.len());
                let skip = match (policy, existing) {
                    (Overwrite::SkipExisting, Some(_)) => true,
                    (Overwrite::IfSizeDiffers, Some(n)) => n == size,
                    _ => false,
                };
                if skip {
                    let mut a = lock(&agg);
                    a.skipped += 1;
                    a.files_done += 1;
                    a.bytes_done += size;
                    prog(&a.snapshot());
                    return;
                }
                let last = Mutex::new(0u64);
                let res = sftp::download_c(&sftp, &rpath, &lpath, &cancel, |done, _| {
                    let mut l = last.lock().unwrap_or_else(|p| p.into_inner());
                    let delta = done.saturating_sub(*l);
                    *l = done;
                    let mut a = lock(&agg);
                    a.bytes_done += delta;
                    prog(&a.snapshot());
                })
                .await;
                let mut a = lock(&agg);
                a.files_done += 1;
                match res {
                    Ok(n) => {
                        a.ok_files += 1;
                        a.ok_bytes += n;
                    }
                    Err(err) if err.to_string().contains("cancelled") => {}
                    Err(err) => a.error(format!("{rpath}: {err}")),
                }
                prog(&a.snapshot());
            }
        },
    )
    .await;
    Ok(finish(
        &agg,
        plan.skipped,
        plan.symlinks,
        ndirs,
        cancel.load(Ordering::Relaxed),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(ex: &[&str]) -> TreeOptions {
        TreeOptions {
            excludes: ex.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn glob_cases() {
        for (p, t, want) in [
            ("*", "anything", true),
            ("*.log", "a.log", true),
            ("*.log", "a.logx", false),
            ("a?c", "abc", true),
            ("a?c", "ac", false),
            ("a*b*c", "aXXbYYc", true),
            ("a*b*c", "aXXbYY", false),
            ("", "", true),
            ("", "x", false),
            ("**", "", true),
            ("é*", "été", true),
        ] {
            assert_eq!(glob_match(p, t), want, "{p} vs {t}");
        }
    }

    #[test]
    fn exclusion_rules() {
        let ex = vec![
            "node_modules/".to_string(),
            "*.tmp".to_string(),
            ".git/".to_string(),
        ];
        assert!(excluded(&ex, "node_modules", true));
        assert!(
            !excluded(&ex, "node_modules", false),
            "a trailing slash only matches folders"
        );
        assert!(excluded(&ex, "a.tmp", false) && excluded(&ex, "a.tmp", true));
        assert!(!excluded(&ex, "src", true));
    }

    #[test]
    fn safe_components() {
        for ok in ["file.txt", "my file", "é.txt", ".hidden", "a-b_c"] {
            assert!(safe_component(ok), "{ok}");
        }
        for bad in [
            "",
            ".",
            "..",
            "a/b",
            "a\\b",
            "a\0b",
            "a\nb",
            "\x1b[31m",
            &"x".repeat(300),
        ] {
            assert!(!safe_component(bad), "{bad:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_reserved_names() {
        for bad in [
            "CON", "nul.txt", "COM1", "lpt9.log", "a:b", "a?", "end.", "end ",
        ] {
            assert!(!safe_component(bad), "{bad}");
        }
        assert!(safe_component("COM0") && safe_component("console"));
    }

    #[test]
    fn local_scan_builds_a_complete_plan() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        std::fs::create_dir_all(r.join("src/deep/er")).unwrap();
        std::fs::create_dir_all(r.join("empty")).unwrap();
        std::fs::create_dir_all(r.join("node_modules/x")).unwrap();
        std::fs::write(r.join("a.txt"), "aa").unwrap();
        std::fs::write(r.join("src/b.rs"), "bbb").unwrap();
        std::fs::write(r.join("src/deep/er/c.txt"), "c").unwrap();
        std::fs::write(r.join("skip.tmp"), "x").unwrap();
        std::fs::write(r.join("node_modules/x/y.js"), "x").unwrap();
        std::fs::write(r.join("old.bin.tersh-part"), "partial").unwrap();
        std::fs::write(r.join("unicode é ü 日本.txt"), "u").unwrap();
        let plan = scan_local(
            r,
            "/dst",
            &opts(&["node_modules/", "*.tmp"]),
            &AtomicBool::new(false),
        );
        let mut files: Vec<&str> = plan.files.iter().map(|f| f.1.as_str()).collect();
        files.sort();
        assert_eq!(
            files,
            vec![
                "/dst/a.txt",
                "/dst/src/b.rs",
                "/dst/src/deep/er/c.txt",
                "/dst/unicode é ü 日本.txt"
            ]
        );
        assert!(
            plan.dirs.contains(&"/dst/empty".to_string())
                && plan.dirs.contains(&"/dst/src/deep/er".to_string())
        );
        assert!(!plan.dirs.iter().any(|d| d.contains("node_modules")));
        assert_eq!(plan.skipped, 2);
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_and_loops_are_never_followed() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        std::fs::create_dir(r.join("real")).unwrap();
        std::fs::write(r.join("real/f"), "x").unwrap();
        std::os::unix::fs::symlink(".", r.join("loop")).unwrap();
        std::os::unix::fs::symlink("/etc", r.join("etc-link")).unwrap();
        std::os::unix::fs::symlink("real/f", r.join("file-link")).unwrap();
        let plan = scan_local(r, "/d", &opts(&[]), &AtomicBool::new(false));
        assert_eq!(plan.files.len(), 1);
        assert_eq!(plan.symlinks, 3);
    }

    #[test]
    fn very_deep_trees_stop_at_the_limit_without_crashing() {
        let d = tempfile::tempdir().unwrap();
        let mut p = d.path().to_path_buf();
        for i in 0..(MAX_DEPTH + 8) {
            p = p.join(format!("d{i}"));
        }
        if std::fs::create_dir_all(&p).is_err() {
            return; // path too long on this platform: nothing to test
        }
        let plan = scan_local(d.path(), "/d", &opts(&[]), &AtomicBool::new(false));
        assert!(
            plan.errors.iter().any(|e| e.contains("deeper")),
            "{:?}",
            plan.errors
        );
        assert!(plan.dirs.len() <= MAX_DEPTH + 1);
    }

    #[test]
    fn many_files_are_planned_quickly() {
        let d = tempfile::tempdir().unwrap();
        for i in 0..3000 {
            std::fs::write(d.path().join(format!("f{i:05}")), "x").unwrap();
        }
        let plan = scan_local(d.path(), "/d", &opts(&[]), &AtomicBool::new(false));
        assert_eq!(plan.files.len(), 3000);
    }

    #[test]
    fn cancellation_stops_the_scan() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("a")).unwrap();
        let plan = scan_local(d.path(), "/d", &opts(&[]), &AtomicBool::new(true));
        assert!(plan.files.is_empty() && plan.dirs.len() == 1);
    }

    #[test]
    fn unreadable_root_is_an_error_not_a_panic() {
        let plan = scan_local(
            Path::new("/definitely/not/here"),
            "/d",
            &opts(&[]),
            &AtomicBool::new(false),
        );
        assert_eq!(plan.errors.len(), 1);
    }
}
