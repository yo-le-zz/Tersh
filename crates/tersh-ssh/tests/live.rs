//! Integration tests against a real OpenSSH server.
//!
//! They are skipped unless these variables are set:
//!   TERSH_TEST_SSH_PORT  port of a local sshd
//!   TERSH_TEST_SSH_USER  login name
//!   TERSH_TEST_SSH_KEY   private key authorized for that user
//!   TERSH_TEST_SSH_PASS  password of that user
//! CI sets them up with a throw-away sshd (see .github/workflows/ci.yml).

use tersh_core::known_hosts::KnownHosts;
use tersh_core::metrics;
use tersh_core::model::{Auth, Server};
use tersh_core::vault::Secret;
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
async fn sftp_roundtrip_with_resume() {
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

    // Full download, then a resumed one from a truncated local copy.
    let dl = dir.path().join("dl.bin");
    sftp::download(&f, &remote, &dl, |_, _| {}).await.unwrap();
    assert_eq!(std::fs::read(&dl).unwrap(), data);
    std::fs::write(&dl, &data[..100_000]).unwrap();
    let mut first = None;
    sftp::download(&f, &remote, &dl, |d, _| {
        first.get_or_insert(d);
    })
    .await
    .unwrap();
    assert!(
        first.unwrap() > 100_000,
        "download must resume, not restart"
    );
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
