//! SFTP explorer: navigation, transfers, copy/move, permissions, search,
//! folder comparison and editing remote files with the local editor.

use crate::app::{App, ConfirmAction, Ev, Modal, PromptKind, Screen, SftpState};
use crate::util;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tersh_core::admin::shell_quote;
use tersh_core::dircmp::{self, Item};
use tersh_ssh::sftp;
use tersh_ssh::transfer::{self, ProgressFn, TreeOptions, TreeProgress, TreeReport};
use tersh_ssh::SshError;

const EDIT_MAX: u64 = 5 * 1024 * 1024;

/// True when two destinations are the same place or one contains the other.
fn overlaps(a: &str, b: &str) -> bool {
    let inside = |x: &str, y: &str| {
        x.strip_prefix(y)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || y.ends_with('/'))
    };
    inside(a, b) || inside(b, a)
}

/// Names come from the server: never let control characters reach the screen.
fn printable(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

fn tree_note(p: &TreeProgress) -> String {
    let current = p.current.rsplit(['/', '\\']).next().unwrap_or("");
    format!(
        "{}/{} files · {}",
        p.files_done,
        p.files_total,
        printable(current)
    )
}

fn tree_summary(r: &TreeReport) -> String {
    let mut s = format!(
        "{}: {} files, {}",
        if r.cancelled { "cancelled" } else { "done" },
        r.files,
        util::human_bytes(r.bytes as f64)
    );
    for (n, what) in [
        (r.skipped, "skipped"),
        (r.symlinks_skipped, "links ignored"),
        (r.error_count, "errors"),
    ] {
        if n > 0 {
            s.push_str(&format!(", {n} {what}"));
        }
    }
    s
}

/// Resolves a user-typed remote path against the current directory.
pub fn resolve_remote(cwd: &str, input: &str) -> String {
    if input.starts_with('/') {
        input.to_string()
    } else {
        util::join_remote(cwd, input)
    }
}

pub fn valid_mode(s: &str) -> bool {
    (3..=4).contains(&s.len()) && s.chars().all(|c| ('0'..='7').contains(&c))
}

/// Characters allowed in a `find` pattern typed by the user.
pub fn valid_pattern(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.chars()
            .all(|c| c.is_alphanumeric() || "._-* ".contains(c))
}

/// Runs the user's editor on `path`; returns true when the content changed.
pub fn launch_editor(path: &std::path::Path) -> Result<bool, String> {
    let before = std::fs::read(path).map_err(|e| e.to_string())?;
    let editor = std::env::var("VISUAL")
        .or_else(|_| std::env::var("EDITOR"))
        .unwrap_or_else(|_| {
            if cfg!(windows) {
                "notepad".into()
            } else {
                "vi".into()
            }
        });
    let mut parts = editor.split_whitespace();
    let prog = parts.next().ok_or("empty editor command")?;
    let status = std::process::Command::new(prog)
        .args(parts)
        .arg(path)
        .status()
        .map_err(|e| format!("cannot start '{editor}': {e}"))?;
    if !status.success() {
        return Err(format!("editor exited with {status}"));
    }
    let after = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(tersh_core::repo::sha256_hex(&before) != tersh_core::repo::sha256_hex(&after))
}

impl App {
    pub fn sftp_open(&mut self, id: &str) {
        let Some(c) = self.conns.get_mut(id) else {
            return;
        };
        if c.sftp.is_some() || c.sftp_opening {
            return;
        }
        c.sftp_opening = true;
        let (session, tx, id) = (c.session.clone(), self.tx(), id.to_string());
        self.rt.spawn(async move {
            let res = async {
                let s = session.open_sftp().await?;
                let cwd = s
                    .canonicalize(".")
                    .await
                    .map_err(|e| SshError::Sftp(e.to_string()))?
                    .to_string();
                let entries = sftp::list(&s, &cwd).await?;
                Ok::<_, SshError>((Arc::new(s), cwd, entries))
            }
            .await;
            let _ = tx.send(match res {
                Ok((s, cwd, e)) => Ev::SftpReady(id, s, cwd, e),
                Err(e) => Ev::SftpErr(id, e.to_string()),
            });
        });
    }

    pub fn sftp_go(&mut self, id: &str, path: String) {
        let Some(s) = self.conns.get(id).and_then(|c| c.sftp.as_ref()) else {
            return;
        };
        let (sess, tx, id) = (s.session.clone(), self.tx(), id.to_string());
        self.rt.spawn(async move {
            let res = async {
                let abs = sess
                    .canonicalize(path.as_str())
                    .await
                    .map_err(|e| SshError::Sftp(e.to_string()))?
                    .to_string();
                let entries = sftp::list(&sess, &abs).await?;
                Ok::<_, SshError>((abs, entries))
            }
            .await;
            let _ = tx.send(match res {
                Ok((p, e)) => Ev::SftpListed(id, p, e),
                Err(e) => Ev::SftpErr(id, e.to_string()),
            });
        });
    }

    pub fn sftp_refresh(&mut self, id: &str) {
        if let Some(cwd) = self
            .conns
            .get(id)
            .and_then(|c| c.sftp.as_ref())
            .map(|s| s.cwd.clone())
        {
            self.sftp_go(id, cwd);
        }
    }

    fn sftp_state(&self) -> Option<(String, &SftpState)> {
        let id = self.active.clone()?;
        let s = self.conns.get(&id)?.sftp.as_ref()?;
        Some((id, s))
    }

    /// Registers a transfer and returns its cancel flag. Refused while another
    /// transfer writes to the same destination: both would share one partial file.
    fn start_transfer(&mut self, label: &str, target: String) -> Option<Arc<AtomicBool>> {
        if self
            .tree_cancels
            .values()
            .any(|(_, other)| overlaps(other, &target))
        {
            self.notify(
                format!("{label}: a transfer to this place is running"),
                true,
            );
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.tree_cancels
            .insert(label.to_string(), (cancel.clone(), target));
        self.transfers.insert(label.to_string(), (0, 0));
        Some(cancel)
    }

    /// Label shown in the status bar and key identifying the destination.
    fn transfer_names(
        &self,
        id: &str,
        upload: bool,
        local: &Path,
        remote: &str,
    ) -> (String, String) {
        let server = self.conns.get(id).map_or("?", |c| c.server.name.as_str());
        let verb = if upload { "upload" } else { "download" };
        let target = if upload {
            format!("{id}:{remote}")
        } else {
            local.to_string_lossy().replace('\\', "/")
        };
        (format!("{verb} {server}:{remote}"), target)
    }

    /// Returns false when the transfer could not be started.
    pub fn sftp_transfer(
        &mut self,
        id: &str,
        upload: bool,
        local: PathBuf,
        remote: String,
    ) -> bool {
        let Some(s) = self.conns.get(id).and_then(|c| c.sftp.as_ref()) else {
            return false;
        };
        let (sess, tx) = (s.session.clone(), self.tx());
        let (label, target) = self.transfer_names(id, upload, &local, &remote);
        let Some(cancel) = self.start_transfer(&label, target) else {
            return false;
        };
        self.audit("transfer", "", &label);
        // Small files (edits in particular) never wait behind large transfers.
        let small = upload && std::fs::metadata(&local).is_ok_and(|m| m.len() <= EDIT_MAX);
        let slots = self.transfer_slots.clone();
        self.rt.spawn(async move {
            let _slot = if small {
                None
            } else {
                slots.acquire_owned().await.ok()
            };
            if cancel.load(Ordering::Relaxed) {
                let _ = tx.send(Ev::TransferDone(label, Err("cancelled".into())));
                return;
            }
            let last = Mutex::new(Instant::now() - Duration::from_secs(1));
            let (ptx, plabel) = (tx.clone(), label.clone());
            let progress = move |d: u64, t: u64| {
                if let Ok(mut l) = last.lock() {
                    if l.elapsed() > Duration::from_millis(100) || d == t {
                        *l = Instant::now();
                        let _ = ptx.send(Ev::Progress(plabel.clone(), d, t));
                    }
                }
            };
            let res = if upload {
                sftp::upload_c(&sess, &local, &remote, &cancel, progress).await
            } else {
                sftp::download_c(&sess, &remote, &local, &cancel, progress).await
            };
            let _ = tx.send(Ev::TransferDone(label, res.map_err(|e| e.to_string())));
        });
        true
    }

    /// Sends or fetches a whole folder. Files already there with the same size are skipped.
    pub fn sftp_tree_transfer(&mut self, id: &str, upload: bool, local: PathBuf, remote: String) {
        let Some(s) = self.conns.get(id).and_then(|c| c.sftp.as_ref()) else {
            return;
        };
        let (sess, tx) = (s.session.clone(), self.tx());
        let (label, target) = self.transfer_names(id, upload, &local, &remote);
        let Some(cancel) = self.start_transfer(&label, target) else {
            return;
        };
        self.transfer_notes
            .insert(label.clone(), "queued or scanning...".into());
        self.audit("transfer", "", &label);
        let slots = self.transfer_slots.clone();
        let excludes = self.config.sync_excludes.clone();
        self.rt.spawn(async move {
            let _slot = slots.acquire_owned().await.ok();
            let last = Mutex::new(Instant::now() - Duration::from_secs(1));
            let (ptx, plabel) = (tx.clone(), label.clone());
            let progress: ProgressFn = Arc::new(move |p: &TreeProgress| {
                let Ok(mut l) = last.lock() else { return };
                if l.elapsed() < Duration::from_millis(100) && p.files_done < p.files_total {
                    return;
                }
                *l = Instant::now();
                let done = p.bytes_done.min(p.bytes_total);
                let _ = ptx.send(Ev::Progress(plabel.clone(), done, p.bytes_total));
                let _ = ptx.send(Ev::TreeNote(plabel.clone(), tree_note(p)));
            });
            let opts = TreeOptions {
                excludes,
                ..Default::default()
            };
            let res = if upload {
                transfer::upload_tree(sess, &local, &remote, &opts, progress, cancel).await
            } else {
                transfer::download_tree(sess, &remote, &local, &opts, progress, cancel).await
            };
            let _ = tx.send(match res {
                Ok(report) => Ev::TreeDone(label, report),
                Err(e) => Ev::TransferDone(label, Err(e.to_string())),
            });
        });
    }

    pub fn transfer_finished(&mut self, label: &str) {
        self.transfers.remove(label);
        self.tree_cancels.remove(label);
        self.transfer_notes.remove(label);
    }

    pub fn on_tree_done(&mut self, label: String, report: TreeReport) {
        self.transfer_finished(&label);
        let failed = report.error_count > 0;
        let summary = tree_summary(&report);
        if failed {
            let mut lines = vec![summary.clone(), String::new()];
            lines.extend(report.errors.iter().map(|e| printable(e)));
            let hidden = report
                .error_count
                .saturating_sub(report.errors.len() as u64);
            if hidden > 0 {
                lines.push(format!("... and {hidden} more errors"));
            }
            self.last_report = Some((label.clone(), lines));
        }
        self.notify(format!("{label}: {summary}"), failed);
        // Never steal the keyboard from a dialog or another screen.
        if failed && self.screen == Screen::Sftp && matches!(self.modal, Modal::None) {
            self.show_last_report();
        }
        if let Some(id) = self.active.clone() {
            self.sftp_refresh(&id);
        }
    }

    fn show_last_report(&mut self) {
        match &self.last_report {
            Some((title, lines)) => {
                self.modal = Modal::Text {
                    title: title.clone(),
                    lines: lines.clone(),
                    scroll: 0,
                }
            }
            None => self.notify("no transfer errors to show", false),
        }
    }

    /// Stops every running transfer. Partial files are kept so they can resume.
    pub fn cancel_transfers(&mut self) {
        if self.tree_cancels.is_empty() {
            self.notify("no transfer is running", false);
            return;
        }
        for (cancel, _) in self.tree_cancels.values() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.notify("cancelling transfers...", false);
    }

    /// Uploads a local file or folder into the current remote directory.
    pub fn upload_local(&mut self, local: PathBuf) {
        let Some((id, s)) = self.sftp_state() else {
            self.notify("open SFTP on a connected server first", true);
            return;
        };
        let cwd = s.cwd.clone();
        match local
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(util::safe_local_name)
        {
            Some(name) if local.is_file() => {
                let remote = util::join_remote(&cwd, name);
                self.sftp_transfer(&id, true, local, remote);
            }
            Some(name) if local.is_dir() => {
                let remote = util::join_remote(&cwd, name);
                self.sftp_tree_transfer(&id, true, local, remote);
            }
            _ => self.notify("not a readable file or folder", true),
        }
    }

    pub fn sftp_delete(&mut self, id: &str, path: String, is_dir: bool) {
        let Some(s) = self.conns.get(id).and_then(|c| c.sftp.as_ref()) else {
            return;
        };
        let (sess, tx) = (s.session.clone(), self.tx());
        let label = format!("delete {path}");
        self.audit("delete", &self.server_name(id), &path);
        self.rt.spawn(async move {
            let r = if is_dir {
                sftp::remove_dir(&sess, &path).await
            } else {
                sftp::remove_file(&sess, &path).await
            };
            let _ = tx.send(Ev::TransferDone(
                label,
                r.map(|_| 0).map_err(|e| e.to_string()),
            ));
        });
    }

    pub fn sftp_key(&mut self, k: KeyEvent) {
        let Some(id) = self.active.clone() else {
            return;
        };
        // These work even while the connection has no open SFTP view.
        match k.code {
            KeyCode::Char('X') => return self.cancel_transfers(),
            KeyCode::Char('E') => return self.show_last_report(),
            _ => {}
        }
        if self.conns.get(&id).is_some_and(|c| c.sftp.is_none()) {
            if k.code == KeyCode::Enter {
                self.sftp_open(&id);
            }
            return;
        }
        let Some((_, s)) = self.sftp_state() else {
            return;
        };
        let entry = s.entries.get(s.sel).cloned();
        let cwd = s.cwd.clone();
        let prompt = |app: &mut App, title: String, input: String, kind: PromptKind| {
            app.modal = Modal::Prompt { title, input, kind }
        };
        match k.code {
            KeyCode::Enter => {
                if let Some(e) = entry {
                    if e.is_dir {
                        self.sftp_go(&id, util::join_remote(&cwd, &e.name));
                    }
                }
            }
            KeyCode::Backspace | KeyCode::Left | KeyCode::Char('h') => {
                self.sftp_go(&id, util::parent_remote(&cwd))
            }
            KeyCode::Char('r') => self.sftp_refresh(&id),
            KeyCode::Char('n') => prompt(
                self,
                "New remote directory".into(),
                String::new(),
                PromptKind::Mkdir,
            ),
            KeyCode::Char('u') => prompt(
                self,
                "Local file or folder to upload (or drop it here)".into(),
                String::new(),
                PromptKind::Upload,
            ),
            KeyCode::Char('f') => prompt(
                self,
                format!("Find files under {cwd} (name pattern)"),
                String::new(),
                PromptKind::FindFiles,
            ),
            KeyCode::Char('C') => prompt(
                self,
                format!("Compare {cwd} with local folder"),
                ".".into(),
                PromptKind::CompareLocal,
            ),
            KeyCode::Char('a') => {
                self.modal = Modal::Palette {
                    input: "SFTP:".into(),
                    sel: 0,
                }
            }
            KeyCode::Char('m') => {
                if let Some(e) = entry {
                    prompt(
                        self,
                        format!("Rename '{}' to", e.name),
                        e.name.clone(),
                        PromptKind::Rename(e.name),
                    );
                }
            }
            KeyCode::Char('c') => {
                if let Some(e) = entry {
                    prompt(
                        self,
                        format!("Copy '{}' to (path)", e.name),
                        String::new(),
                        PromptKind::Copy(e.name),
                    );
                }
            }
            KeyCode::Char('M') => {
                if let Some(e) = entry {
                    prompt(
                        self,
                        format!("Move '{}' to (path)", e.name),
                        String::new(),
                        PromptKind::Move(e.name),
                    );
                }
            }
            KeyCode::Char('p') => {
                if let Some(e) = entry {
                    prompt(
                        self,
                        format!("New permissions for '{}' (octal, now {})", e.name, e.perms),
                        String::new(),
                        PromptKind::Chmod(e.name),
                    );
                }
            }
            KeyCode::Char('d') => {
                if let Some(e) = entry {
                    let remote = util::join_remote(&cwd, &e.name);
                    let name =
                        util::safe_local_name(&e.name).filter(|n| transfer::safe_component(n));
                    let Some(name) = name else {
                        self.notify("this name cannot be used locally", true);
                        return;
                    };
                    let local = std::env::current_dir().unwrap_or_default().join(name);
                    if !e.is_dir {
                        self.sftp_transfer(&id, false, local, remote);
                    } else if local.exists() && !local.is_dir() {
                        self.notify(format!("{name} already exists and is not a folder"), true);
                    } else {
                        self.sftp_tree_transfer(&id, false, local, remote);
                    }
                }
            }
            KeyCode::Char('e') => {
                if let Some(e) = entry {
                    if e.is_dir || util::safe_local_name(&e.name).is_none() {
                        self.notify("select a regular file to edit", true);
                        return;
                    }
                    self.edit_remote(&id, util::join_remote(&cwd, &e.name), e.name);
                }
            }
            KeyCode::Char('x') => {
                if let Some(e) = entry {
                    self.modal = Modal::Confirm {
                        text: format!(
                            "Delete remote {} '{}'? Press y to confirm.",
                            if e.is_dir {
                                "directory (must be empty)"
                            } else {
                                "file"
                            },
                            e.name
                        ),
                        action: ConfirmAction::DeleteRemote(
                            id.clone(),
                            util::join_remote(&cwd, &e.name),
                            e.is_dir,
                        ),
                    };
                }
            }
            _ => {}
        }
    }

    fn edit_remote(&mut self, id: &str, remote: String, name: String) {
        let Some(s) = self.conns.get(id).and_then(|c| c.sftp.as_ref()) else {
            return;
        };
        let (sess, tx, id) = (s.session.clone(), self.tx(), id.to_string());
        self.notify(format!("downloading {name} for editing..."), false);
        self.rt.spawn(async move {
            let res: Result<PathBuf, String> = async {
                let size = sess
                    .metadata(remote.as_str())
                    .await
                    .map_err(|e| e.to_string())?
                    .len();
                if size > EDIT_MAX {
                    return Err(format!("file is larger than {} MB", EDIT_MAX / 1024 / 1024));
                }
                let dir = std::env::temp_dir()
                    .join(format!("tersh-edit-{}", tersh_core::model::new_id()));
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
                }
                let local = dir.join(&name);
                sftp::download(&sess, &remote, &local, |_, _| {})
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(local)
            }
            .await;
            let _ = tx.send(match res {
                Ok(l) => Ev::EditReady(id, remote, l),
                Err(e) => Ev::SftpErr(id, format!("edit: {e}")),
            });
        });
    }

    /// Called by the main loop after the editor closed.
    pub fn finish_edit(
        &mut self,
        id: &str,
        remote: String,
        local: PathBuf,
        result: Result<bool, String>,
    ) {
        match result {
            Ok(true) => {
                self.notify("saving changes to the server...", false);
                if !self.sftp_transfer(id, true, local.clone(), remote) {
                    // Keep the edited copy: it is the only one holding the changes.
                    self.notify(format!("not uploaded, kept in {}", local.display()), true);
                    return;
                }
            }
            Ok(false) => self.notify("no change, nothing uploaded", false),
            Err(e) => self.notify(e, true),
        }
        // The temporary copy is removed once the upload had time to read it.
        let dir = local.parent().map(PathBuf::from);
        if let Some(d) = dir {
            self.rt.spawn(async move {
                tokio::time::sleep(Duration::from_secs(120)).await;
                let _ = std::fs::remove_dir_all(d);
            });
        }
    }

    pub fn files_prompt(&mut self, kind: PromptKind, input: String) {
        let Some((id, s)) = self.sftp_state() else {
            return;
        };
        let (sess, cwd, tx) = (s.session.clone(), s.cwd.clone(), self.tx());
        let entries: Vec<Item> = s
            .entries
            .iter()
            .map(|e| Item {
                name: e.name.clone(),
                is_dir: e.is_dir,
                size: e.size,
            })
            .collect();
        match kind {
            PromptKind::Upload => {
                for p in crate::util_more::dropped_paths(&input) {
                    self.upload_local(p);
                }
            }
            PromptKind::Mkdir | PromptKind::Rename(_) => {
                if input.contains('/') {
                    self.notify("use a name, not a path", true);
                    return;
                }
                let target = util::join_remote(&cwd, &input);
                let (label, old) = match &kind {
                    PromptKind::Rename(o) => {
                        (format!("rename {o}"), Some(util::join_remote(&cwd, o)))
                    }
                    _ => (format!("mkdir {input}"), None),
                };
                self.rt.spawn(async move {
                    let r = match old {
                        Some(o) => sftp::rename(&sess, &o, &target).await,
                        None => sftp::mkdir(&sess, &target).await,
                    };
                    let _ = tx.send(Ev::TransferDone(
                        label,
                        r.map(|_| 0).map_err(|e| e.to_string()),
                    ));
                });
            }
            PromptKind::Move(old) => {
                let (from, to) = (util::join_remote(&cwd, &old), resolve_remote(&cwd, &input));
                let label = format!("move {old}");
                self.rt.spawn(async move {
                    let r = sftp::rename(&sess, &from, &to).await;
                    let _ = tx.send(Ev::TransferDone(
                        label,
                        r.map(|_| 0).map_err(|e| e.to_string()),
                    ));
                });
            }
            PromptKind::Copy(old) => {
                // SFTP has no copy primitive: use cp on the server (quoted).
                let cmd = format!(
                    "cp -a {} {} 2>&1",
                    shell_quote(&util::join_remote(&cwd, &old)),
                    shell_quote(&resolve_remote(&cwd, &input))
                );
                self.exec_report(&id, format!("copy {old}"), cmd);
            }
            PromptKind::Chmod(old) => {
                if !valid_mode(&input) {
                    self.notify("permissions must be octal, e.g. 644 or 0755", true);
                    return;
                }
                let cmd = format!(
                    "chmod {input} {} 2>&1",
                    shell_quote(&util::join_remote(&cwd, &old))
                );
                self.exec_report(&id, format!("chmod {input} {old}"), cmd);
            }
            PromptKind::FindFiles => {
                if !valid_pattern(&input) {
                    self.notify(
                        "pattern may only contain letters, digits and . _ - * space",
                        true,
                    );
                    return;
                }
                let cmd = format!(
                    "find {} -iname {} 2>/dev/null | head -n 200",
                    shell_quote(&cwd),
                    shell_quote(&format!("*{}*", input.trim_matches('*')))
                );
                let title = format!("Results for '{input}'");
                self.exec_bg(&id, cmd, 30, move |r| match r {
                    Ok(o) => Ev::Text(
                        title,
                        if o.stdout.trim().is_empty() {
                            vec!["No match.".into()]
                        } else {
                            o.stdout.lines().map(str::to_string).collect()
                        },
                    ),
                    Err(e) => Ev::Notice(format!("find: {e}"), true),
                });
            }
            PromptKind::CompareLocal => {
                let mut local = Vec::new();
                match std::fs::read_dir(&input) {
                    Ok(rd) => {
                        for e in rd.flatten() {
                            if let (Some(n), Ok(m)) =
                                (e.file_name().to_str().map(str::to_string), e.metadata())
                            {
                                local.push(Item {
                                    name: n,
                                    is_dir: m.is_dir(),
                                    size: m.len(),
                                });
                            }
                        }
                    }
                    Err(e) => {
                        self.notify(format!("{input}: {e}"), true);
                        return;
                    }
                }
                let d = dircmp::compare(&entries, &local);
                let mut lines = vec![format!("remote {cwd}  <->  local {input}"), String::new()];
                lines.extend(
                    d.only_left
                        .iter()
                        .map(|n| format!("  only on server : {n}")),
                );
                lines.extend(
                    d.only_right
                        .iter()
                        .map(|n| format!("  only local     : {n}")),
                );
                lines.extend(
                    d.different
                        .iter()
                        .map(|n| format!("  different      : {n}")),
                );
                lines.push(format!(
                    "\n{} identical, {} differ, {} server-only, {} local-only",
                    d.same.len(),
                    d.different.len(),
                    d.only_left.len(),
                    d.only_right.len()
                ));
                self.modal = Modal::Text {
                    title: "Folder comparison".into(),
                    lines,
                    scroll: 0,
                };
            }
            _ => {}
        }
    }

    fn exec_report(&mut self, id: &str, label: String, cmd: String) {
        self.exec_bg(id, cmd, 30, move |r| match r {
            Ok(o) if o.code == Some(0) => Ev::TransferDone(label, Ok(0)),
            Ok(o) => Ev::TransferDone(
                label,
                Err(format!("{}{}", o.stdout, o.stderr).trim().to_string()),
            ),
            Err(e) => Ev::TransferDone(label, Err(e.to_string())),
        });
    }

    pub fn run_sftp_action(&mut self, plugin: &str, name: &str) {
        let Some((id, s)) = self.sftp_state() else {
            self.notify("open SFTP first", true);
            return;
        };
        let file = s.entries.get(s.sel).map(|e| e.name.clone());
        let data =
            serde_json::json!({ "name": name, "server_id": id, "path": s.cwd, "file": file });
        self.send_plugin_event(plugin, "sftp_action", data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_path_resolution() {
        assert_eq!(resolve_remote("/home/a", "/etc/x"), "/etc/x");
        assert_eq!(resolve_remote("/home/a", "b/c"), "/home/a/b/c");
        assert_eq!(resolve_remote("/", "b"), "/b");
    }

    #[test]
    fn mode_and_pattern_validation() {
        for ok in ["644", "0755", "7777"] {
            assert!(valid_mode(ok), "{ok}");
        }
        for bad in ["64", "888", "u+x", "12345", ""] {
            assert!(!valid_mode(bad), "{bad}");
        }
        assert!(valid_pattern("*.log") && valid_pattern("my file"));
        for bad in ["a;b", "$(x)", "a'b", "", "`id`"] {
            assert!(!valid_pattern(bad), "{bad}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn editor_change_detection() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("f.txt");
        std::fs::write(&f, "a").unwrap();
        // `true` leaves the file untouched; a shell one-liner appends to it.
        std::env::set_var("VISUAL", "true");
        assert_eq!(launch_editor(&f), Ok(false));
        let script = d.path().join("ed.sh");
        std::fs::write(&script, "#!/bin/sh\necho more >> \"$1\"\n").unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::env::set_var("VISUAL", script.to_str().unwrap());
        assert_eq!(launch_editor(&f), Ok(true));
        std::env::set_var("VISUAL", "definitely-not-an-editor-xyz");
        assert!(launch_editor(&f).is_err());
    }
}
