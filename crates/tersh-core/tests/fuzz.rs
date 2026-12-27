//! Every parser of untrusted text must answer, never panic.

use std::collections::BTreeMap;
use tersh_core::{
    admin, agent, b64, discovery, keybindings, metrics, netguard, plugin, repo, ssh_config, theme,
    vault, version,
};
use tersh_testutil::Rng;

const SAMPLES: &[&str] = &[
    "",
    "cpu  1 2 3 4\nMemTotal: 100 kB\nMemAvailable: 50 kB\n/dev/sda1 100 50 50 50% /\neth0: 1 2 3\n",
    "Host web\n  HostName 10.0.0.1\n  User root\n  Port 22\n  ProxyJump a,b\n",
    "name='x'\nauthor='y'\nversion='1.0.0'\n[colors]\nbg='#000000'\nfg='#ffffff'\n",
    "id='p'\nname='P'\nversion='1.0.0'\napi='>=1.0.0,<2.0.0'\nentry='run'\npermissions=['ui']\n",
    "{\"entries\":[{\"id\":\"a\",\"name\":\"A\",\"kind\":\"theme\",\"version\":\"1.0.0\",\"url\":\"https://x/y\",\"sha256\":\"00\"}]}",
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA== user@host",
    "NAME STATE\nnginx.service loaded active running\n",
    "ctrl+shift+p",
    ">=1.2.3,<2.0.0",
    "https://user@host:99999/a/../b?c#d",
    "{\"id\":1,\"type\":\"add_action\",\"name\":\"n\",\"title\":\"t\",\"places\":[\"sftp\"]}",
];

fn hit(s: &str) {
    let _ = metrics::parse(s);
    let _ = admin::parse_caps(s);
    for m in [
        admin::Module::Services,
        admin::Module::Processes,
        admin::Module::Docker,
        admin::Module::Users,
        admin::Module::Packages,
    ] {
        let _ = admin::parse(m, s);
    }
    let _ = admin::is_dangerous(s);
    let _ = ssh_config::parse(s, "user");
    let _ = theme::Theme::from_toml(s);
    let _ = theme::parse_hex(s);
    let _ = theme::slug(s);
    let _ = plugin::Manifest::from_toml(s);
    let _ = serde_json::from_str::<plugin::PluginMsg>(s);
    let _ = repo::Catalog::from_json(s);
    let _ = netguard::parse(s);
    let _ = netguard::redirect_target("https://a/b", s);
    let _ = netguard::redirect_target(s, "c");
    let _ = agent::parse_samples(s);
    let _ = b64::decode(s);
    let _ = b64::pubkey_fingerprint(s);
    let _ = version::Version::parse(s);
    let _ = version::satisfies("1.0.0", s);
    let _ = keybindings::KeySpec::parse(s);
    let _ = keybindings::resolve(&BTreeMap::from([("quit".to_string(), s.to_string())]));
    let _ = discovery::sweep_targets(s);
    if let Ok(mut i) = serde_json::from_str::<discovery::Info>(s) {
        i.tidy();
    }
}

#[test]
fn parsers_survive_noise_and_damaged_input() {
    let mut r = Rng::new(1);
    for i in 0..3000 {
        hit(&r.text(120));
        hit(&r.mutate(SAMPLES[i % SAMPLES.len()]));
    }
    for i in 0..200 {
        hit(&String::from_utf8_lossy(&r.bytes(2000)));
        hit(&SAMPLES[i % SAMPLES.len()].repeat(50));
    }
}

/// `shell_quote` must hand the exact text to a POSIX shell.
#[cfg(unix)]
#[test]
fn shell_quote_round_trips_through_sh() {
    let mut r = Rng::new(2);
    for _ in 0..300 {
        let s = r.text(20).replace('\0', "");
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("printf %s {}", admin::shell_quote(&s)))
            .output()
            .unwrap();
        assert_eq!(out.stdout, s.as_bytes(), "{s:?}");
    }
}

#[test]
fn damaged_vault_files_are_refused_without_panic() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("vault.bin");
    let mut v = vault::Vault::create("passphrase-1").unwrap();
    v.set("a", "b");
    v.save(&file).unwrap();
    let good = std::fs::read(&file).unwrap();
    assert!(vault::Vault::open(&file, "passphrase-1").is_ok());

    let mut r = Rng::new(3);
    // Truncations and header noise are rejected before any expensive work.
    for n in 0..60 {
        std::fs::write(&file, &good[..n]).unwrap();
        assert!(vault::Vault::open(&file, "passphrase-1").is_err());
        std::fs::write(&file, r.bytes(200)).unwrap();
        assert!(vault::Vault::open(&file, "passphrase-1").is_err());
    }
    let mut huge = good.clone();
    huge[6..10].copy_from_slice(&u32::MAX.to_le_bytes());
    std::fs::write(&file, &huge).unwrap();
    assert!(vault::Vault::open(&file, "passphrase-1").is_err());
    let mut flipped = good.clone();
    let last = flipped.len() - 1;
    flipped[last] ^= 1;
    std::fs::write(&file, &flipped).unwrap();
    assert!(vault::Vault::open(&file, "passphrase-1").is_err());
}
