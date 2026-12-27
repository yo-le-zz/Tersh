//! Integration tests against a real OpenSSH server.
//!
//! They are skipped unless these variables are set:
//!   TERSH_TEST_SSH_PORT  port of a local sshd
//!   TERSH_TEST_SSH_USER  login name
//!   TERSH_TEST_SSH_KEY   private key authorized for that user
//!   TERSH_TEST_SSH_PASS  password of that user
//! CI sets them up with a throw-away sshd (see .github/workflows/ci.yml).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::UNIX_EPOCH;
use tersh_core::known_hosts::KnownHosts;
use tersh_core::metrics;
use tersh_core::model::{Auth, Server};
use tersh_core::vault::Secret;
use tersh_ssh::transfer::{download_tree, upload_tree, Overwrite, ProgressFn, TreeOptions};
use tersh_ssh::SftpSession;
use tersh_ssh::{sftp, AuthSecrets, Session, SshError};

struct Env {
    port: u16,
    user: String,
    key: String,
    pass: String,
}

fn env() -> Option<Env> {
    Some(Env {
        port: std::env::var("TERSH_TEST_SSH_PORT").ok()?.parse().ok()?,
        user: std::env::var("TERSH_TEST_SSH_USER").ok()?,
        key: std::env::var("TERSH_TEST_SSH_KEY").ok()?,
        pass: std::env::var("TERSH_TEST_SSH_PASS").ok()?,
    })
}

fn server(e: &Env, auth: Auth) -> Server {
    let mut s = Server::new("t", "127.0.0.1", &e.user, auth);
    s.port = e.port;
    s
}

fn key_auth(e: &Env) -> Auth {
    Auth::Key {
        path: e.key.clone(),
        passphrase_secret: None,
    }
}

async fn trusted(dir: &std::path::Path, e: &Env) -> KnownHosts {
    let file = dir.join("kh");
    let kh = KnownHosts::load(&file).unwrap();
    match Session::connect(&server(e, key_auth(e)), &AuthSecrets::default(), &kh).await {
        Err(SshError::HostKeyUnknown {
            host,
            port,
            algo,
            fingerprint,
        }) => {
            let mut kh = kh;
            kh.trust(&host, port, &algo, &fingerprint).unwrap();
            kh
        }
        other => panic!("expected an unknown host key, got {:?}", other.err()),
    }
}

#[tokio::test]
async fn unknown_host_key_is_never_accepted_silently() {
    let Some(e) = env() else { return };
    let dir = tempfile::tempdir().unwrap();
    let kh = KnownHosts::load(&dir.path().join("kh")).unwrap();
    let r = Session::connect(&server(&e, key_auth(&e)), &AuthSecrets::default(), &kh).await;
    assert!(matches!(r, Err(SshError::HostKeyUnknown { .. })));
}

#[tokio::test]
async fn changed_host_key_is_detected() {
    let Some(e) = env() else { return };
    let dir = tempfile::tempdir().unwrap();
    let mut kh = KnownHosts::load(&dir.path().join("kh")).unwrap();
    kh.trust("127.0.0.1", e.port, "ssh-ed25519", "SHA256:AAAAbogus")
        .unwrap();
    let r = Session::connect(&server(&e, key_auth(&e)), &AuthSecrets::default(), &kh).await;
    assert!(
        matches!(r, Err(SshError::HostKeyChanged { .. })),
        "{:?}",
        r.err()
    );
}

#[tokio::test]
async fn key_auth_exec_and_metrics() {
    let Some(e) = env() else { return };
    let dir = tempfile::tempdir().unwrap();
    let kh = trusted(dir.path(), &e).await;
    let s = Session::connect(&server(&e, key_auth(&e)), &AuthSecrets::default(), &kh)
        .await
        .unwrap();
    let out = s
        .exec("echo hello; echo err >&2; exit 3", 10)
        .await
        .unwrap();
    assert_eq!(out.stdout.trim(), "hello");
    assert_eq!(out.stderr.trim(), "err");
    assert_eq!(out.code, Some(3));
    let probe = s.exec(metrics::PROBE_COMMAND, 15).await.unwrap();
    let snap = metrics::parse(&probe.stdout);
    assert!(snap.mem_total_kb.is_some() && snap.load.is_some() && snap.uptime_secs.is_some());
    assert!(s.exec("sleep 5", 1).await.is_err(), "timeouts must trigger");
    s.disconnect().await;
}

#[tokio::test]
async fn password_auth_and_wrong_password() {
    let Some(e) = env() else { return };
    let dir = tempfile::tempdir().unwrap();
    let kh = trusted(dir.path(), &e).await;
    let auth = Auth::Password { secret: "x".into() };
    let ok = AuthSecrets {
        password: Some(Secret::new(e.pass.clone())),
        key_passphrase: None,
    };
    assert!(Session::connect(&server(&e, auth.clone()), &ok, &kh)
        .await
        .is_ok());
    let bad = AuthSecrets {
        password: Some(Secret::new("definitely-wrong")),
        key_passphrase: None,
    };
    assert!(matches!(
        Session::connect(&server(&e, auth), &bad, &kh).await,
        Err(SshError::Auth(_))
    ));
}

#[tokio::test]
async fn sftp_roundtrip() {
    let Some(e) = env() else { return };
    let dir = tempfile::tempdir().unwrap();
    let kh = trusted(dir.path(), &e).await;
    let s = Session::connect(&server(&e, key_auth(&e)), &AuthSecrets::default(), &kh)
        .await
        .unwrap();
    let f = s.open_sftp().await.unwrap();
    let base = format!("/tmp/tersh-it-{}", std::process::id());
    sftp::mkdir(&f, &base).await.unwrap();

    let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    let local = dir.path().join("src.bin");
    std::fs::write(&local, &data).unwrap();
    let remote = format!("{base}/src.bin");
    sftp::upload(&f, &local, &remote, |_, _| {}).await.unwrap();

    let names = sftp::list(&f, &base).await.unwrap();
    assert_eq!(names.len(), 1);
    assert_eq!(names[0].size, data.len() as u64);

    let dl = dir.path().join("dl.bin");
    sftp::download(&f, &remote, &dl, |_, _| {}).await.unwrap();
    assert_eq!(std::fs::read(&dl).unwrap(), data);

    sftp::rename(&f, &remote, &format!("{base}/moved.bin"))
        .await
        .unwrap();
    sftp::remove_file(&f, &format!("{base}/moved.bin"))
        .await
        .unwrap();
    sftp::remove_dir(&f, &base).await.unwrap();
    assert!(sftp::list(&f, &base).await.is_err());
}

#[tokio::test]
async fn interactive_shell_roundtrip() {
    let Some(e) = env() else { return };
    let dir = tempfile::tempdir().unwrap();
    let kh = trusted(dir.path(), &e).await;
    let s = Session::connect(&server(&e, key_auth(&e)), &AuthSecrets::default(), &kh)
        .await
        .unwrap();
    let (tx, mut rx) = s.start_shell(80, 24).await.unwrap();
    tx.send(tersh_ssh::ShellCmd::Data(
        b"echo tersh-$((20+22))\nexit\n".to_vec(),
    ))
    .unwrap();
    let mut seen = String::new();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    while tokio::time::Instant::now() < deadline {
        match tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv()).await {
            Ok(Some(tersh_ssh::ShellEvent::Data(b))) => seen.push_str(&String::from_utf8_lossy(&b)),
            Ok(Some(tersh_ssh::ShellEvent::Closed)) | Ok(None) => break,
            Err(_) => break,
        }
    }
    assert!(seen.contains("tersh-42"), "shell output was: {seen:?}");
}

/// A connected SFTP session with a local scratch folder and a fresh remote one.
/// The sshd is local, so tests also prepare hostile remote content with std::fs.
struct Bench {
    local: tempfile::TempDir,
    remote: String,
    sftp: Arc<SftpSession>,
    _session: Session,
}

impl Bench {
    async fn new(e: &Env, tag: &str) -> Self {
        let local = tempfile::tempdir().unwrap();
        let kh = trusted(local.path(), e).await;
        let session = Session::connect(&server(e, key_auth(e)), &AuthSecrets::default(), &kh)
            .await
            .unwrap();
        let sftp = Arc::new(session.open_sftp().await.unwrap());
        let remote = format!("/tmp/tersh-tree-{tag}-{}", std::process::id());
        sftp::mkdir(&sftp, &remote).await.unwrap();
        Self {
            local,
            remote,
            sftp,
            _session: session,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.local.path().join(name)
    }

    async fn up(&self, from: &Path, to: &str, o: &TreeOptions) -> tersh_ssh::transfer::TreeReport {
        upload_tree(self.sftp.clone(), from, to, o, quiet(), flag())
            .await
            .unwrap()
    }

    async fn down(
        &self,
        from: &str,
        to: &Path,
        o: &TreeOptions,
    ) -> tersh_ssh::transfer::TreeReport {
        download_tree(self.sftp.clone(), from, to, o, quiet(), flag())
            .await
            .unwrap()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.remote);
    }
}

fn quiet() -> ProgressFn {
    Arc::new(|_| {})
}

fn flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

fn put(root: &Path, rel: &str, data: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

fn mtime(p: &Path) -> u64 {
    let t = std::fs::metadata(p).unwrap().modified().unwrap();
    t.duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn read(p: impl AsRef<Path>) -> Vec<u8> {
    std::fs::read(p).unwrap()
}

#[tokio::test]
async fn tree_roundtrip_at_every_concurrency() {
    let Some(e) = env() else { return };
    let b = Bench::new(&e, "round").await;
    let src = b.path("src");
    for i in 0..300 {
        put(
            &src,
            &format!("d{}/f{i}", i % 7),
            format!("file {i}").as_bytes(),
        );
    }
    put(&src, "big.bin", &vec![7u8; 400_000]);
    put(&src, "empty", b"");
    put(&src, "a/b/c/deep file é.txt", b"deep");
    for concurrency in [1, 4, 16] {
        let o = TreeOptions {
            concurrency,
            ..Default::default()
        };
        let up = b.up(&src, &format!("{}/{concurrency}", b.remote), &o).await;
        assert_eq!((up.files, up.error_count), (303, 0), "{:?}", up.errors);
        let back = b.path(&format!("back{concurrency}"));
        let down = b
            .down(&format!("{}/{concurrency}", b.remote), &back, &o)
            .await;
        assert_eq!(
            (down.files, down.error_count),
            (303, 0),
            "{:?}",
            down.errors
        );
        for rel in ["d3/f10", "big.bin", "empty", "a/b/c/deep file é.txt"] {
            assert_eq!(read(back.join(rel)), read(src.join(rel)), "{rel}");
        }
    }
}

#[cfg(unix)]
#[tokio::test]
async fn hostile_names_links_and_unreadable_files_are_contained() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let Some(e) = env() else { return };
    let b = Bench::new(&e, "hostile").await;
    let root = PathBuf::from(&b.remote);
    put(&root, "good.txt", b"ok");
    put(&root, "..\\..\\evil", b"x");
    put(&root, "new\nline", b"x");
    put(&root, "esc\x1b[2J", b"x");
    put(&root, "secret", b"x");
    std::fs::set_permissions(root.join("secret"), std::fs::Permissions::from_mode(0o000)).unwrap();
    symlink("/etc/passwd", root.join("link")).unwrap();
    symlink(".", root.join("loop")).unwrap();

    let dest = b.path("dest");
    let r = b.down(&b.remote, &dest, &TreeOptions::default()).await;
    assert_eq!(r.files, 1, "{:?}", r.errors);
    assert_eq!(r.symlinks_skipped, 2);
    assert_eq!(r.error_count, 4, "{:?}", r.errors);
    assert!(r.errors.iter().all(|m| !m.contains('\x1b')));
    let mut left: Vec<_> = std::fs::read_dir(&dest)
        .unwrap()
        .map(|d| d.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, ["good.txt"], "nothing unexpected or partial");

    // The same applies to local links when uploading.
    let src = b.path("src");
    put(&src, "real", b"r");
    symlink("/etc/passwd", src.join("link")).unwrap();
    let up = b
        .up(&src, &format!("{}/up", b.remote), &TreeOptions::default())
        .await;
    assert_eq!((up.files, up.symlinks_skipped), (1, 1));
}

#[tokio::test]
async fn cancelled_tree_transfer_stops_and_can_be_repeated() {
    let Some(e) = env() else { return };
    let b = Bench::new(&e, "cancel").await;
    let src = b.path("src");
    for i in 0..40 {
        put(&src, &format!("f{i}"), &vec![i as u8; 200_000]);
    }
    let cancel = flag();
    let stop = cancel.clone();
    let progress: ProgressFn = Arc::new(move |p| {
        if p.bytes_done > 0 {
            stop.store(true, Ordering::Relaxed);
        }
    });
    let to = format!("{}/c", b.remote);
    let opts = TreeOptions::default();
    let r = upload_tree(b.sftp.clone(), &src, &to, &opts, progress, cancel)
        .await
        .unwrap();
    assert!(r.cancelled);
    assert!(r.files < 40);
    assert_eq!(r.error_count, 0, "{:?}", r.errors);

    let again = b.up(&src, &to, &opts).await;
    assert_eq!(again.files + again.skipped, 40, "{:?}", again.errors);
    for i in 0..40 {
        assert_eq!(read(format!("{to}/f{i}")), read(src.join(format!("f{i}"))));
    }
}

#[tokio::test]
async fn partial_files_resume_only_when_the_source_is_unchanged() {
    let Some(e) = env() else { return };
    let b = Bench::new(&e, "resume").await;
    let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    let src = PathBuf::from(&b.remote).join("src.bin");
    std::fs::write(&src, &data).unwrap();
    let remote = format!("{}/src.bin", b.remote);
    let local = b.path("out.bin");
    let fingerprint = format!("{}:{}", data.len(), mtime(&src));

    // Valid partial: the transfer continues where it stopped.
    std::fs::write(b.path("out.bin.tersh-part"), &data[..100_000]).unwrap();
    std::fs::write(b.path("out.bin.tersh-part.meta"), &fingerprint).unwrap();
    let mut first = None;
    sftp::download(&b.sftp, &remote, &local, |d, _| {
        first.get_or_insert(d);
    })
    .await
    .unwrap();
    assert!(first.unwrap() > 100_000);
    assert_eq!(read(&local), data);
    assert!(!b.path("out.bin.tersh-part.meta").exists());

    // Stale partial (other fingerprint): restarted from zero.
    std::fs::write(b.path("out.bin.tersh-part"), vec![0u8; 100_000]).unwrap();
    std::fs::write(b.path("out.bin.tersh-part.meta"), "1:1").unwrap();
    sftp::download(&b.sftp, &remote, &local, |_, _| {})
        .await
        .unwrap();
    assert_eq!(read(&local), data);
}

#[tokio::test]
async fn overwrite_policies_excludes_and_dry_run() {
    let Some(e) = env() else { return };
    let b = Bench::new(&e, "policy").await;
    let src = b.path("src");
    put(&src, "same", b"new!");
    put(&src, "bigger", b"newer content");
    put(&src, "trace.log", b"x");
    put(&src, "node_modules/x", b"x");
    let to = format!("{}/p", b.remote);
    let excludes = vec!["*.log".to_string(), "node_modules/".to_string()];
    let with = |overwrite, dry_run| TreeOptions {
        excludes: excludes.clone(),
        overwrite,
        dry_run,
        ..Default::default()
    };

    let dry = b.up(&src, &to, &with(Overwrite::Always, true)).await;
    assert_eq!((dry.files, dry.skipped), (2, 2));
    assert!(!Path::new(&to).exists(), "a dry run writes nothing");

    b.up(&src, &to, &with(Overwrite::Always, false)).await;
    assert!(!Path::new(&to).join("trace.log").exists());
    assert!(!Path::new(&to).join("node_modules").exists());
    let target = Path::new(&to);
    let reset = || {
        std::fs::write(target.join("same"), b"old!").unwrap();
        std::fs::write(target.join("bigger"), b"old").unwrap();
    };
    for (policy, same, bigger) in [
        (Overwrite::SkipExisting, "old!", "old"),
        (Overwrite::IfSizeDiffers, "old!", "newer content"),
        (Overwrite::Always, "new!", "newer content"),
    ] {
        reset();
        b.up(&src, &to, &with(policy, false)).await;
        assert_eq!(read(target.join("same")), same.as_bytes(), "{policy:?}");
        assert_eq!(read(target.join("bigger")), bigger.as_bytes(), "{policy:?}");
    }
}

#[tokio::test]
async fn jump_host_and_tunnels() {
    use std::io::{Read, Write};
    use tersh_ssh::tunnel::Tunnel;
    let Some(e) = env() else { return };
    let dir = tempfile::tempdir().unwrap();
    let kh = trusted(dir.path(), &e).await;
    let target = server(&e, key_auth(&e));
    let hop = Arc::new(
        Session::connect(&target, &AuthSecrets::default(), &kh)
            .await
            .unwrap(),
    );
    // Through the hop, back to the same test server.
    let far = Session::connect_via(Some(hop.clone()), &target, &AuthSecrets::default(), &kh)
        .await
        .unwrap();
    assert_eq!(far.exec("echo far", 5).await.unwrap().stdout.trim(), "far");

    let fixed = Tunnel::start(hop.clone(), 0, Some(("127.0.0.1".into(), target.port)))
        .await
        .unwrap();
    let socks = Tunnel::start(hop.clone(), 0, None).await.unwrap();
    let (a, b, p) = (fixed.port, socks.port, target.port.to_be_bytes());
    tokio::task::spawn_blocking(move || {
        let banner = |mut s: std::net::TcpStream| {
            let mut buf = [0u8; 4];
            s.read_exact(&mut buf).unwrap();
            assert_eq!(&buf, b"SSH-");
        };
        banner(std::net::TcpStream::connect(("127.0.0.1", a)).unwrap());
        let mut s = std::net::TcpStream::connect(("127.0.0.1", b)).unwrap();
        s.write_all(&[5, 1, 0]).unwrap();
        let mut hello = [0u8; 2];
        s.read_exact(&mut hello).unwrap();
        s.write_all(&[5, 1, 0, 1, 127, 0, 0, 1, p[0], p[1]])
            .unwrap();
        let mut reply = [0u8; 10];
        s.read_exact(&mut reply).unwrap();
        assert_eq!(reply[1], 0);
        banner(s);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn mirror_copies_changes_and_deletes_extras_safely() {
    use tersh_ssh::sync::{apply, compare, Job};
    let Some(e) = env() else { return };
    let b = Bench::new(&e, "sync").await;
    let src = b.path("src");
    put(&src, "a.txt", b"one");
    put(&src, "sub/b.txt", b"two");
    put(&src, "skip.log", b"x");
    let job = Job {
        local: src.clone(),
        remote: format!("{}/m", b.remote),
        push: true,
        excludes: vec!["*.log".into()],
    };
    let run = |mirror| {
        let (b, job) = (&b, &job);
        async move {
            let p = compare(&b.sftp, job).await.unwrap();
            apply(&b._session, &b.sftp, job, &p, mirror, true, &flag()).await
        }
    };
    let first = run(false).await;
    assert_eq!((first.copied, first.verified), (2, 2), "{:?}", first.errors);
    assert_eq!(compare(&b.sftp, &job).await.unwrap().same, 2);
    std::fs::remove_file(src.join("sub/b.txt")).unwrap();
    assert_eq!(run(true).await.deleted, 1);
    assert!(!Path::new(&job.remote).join("sub/b.txt").exists());
    // An emptied source must not wipe the destination.
    std::fs::remove_file(src.join("a.txt")).unwrap();
    let guarded = run(true).await;
    assert_eq!(guarded.deleted, 0);
    assert!(Path::new(&job.remote).join("a.txt").exists());
}
