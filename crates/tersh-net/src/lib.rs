//! Repository access: catalogs, previews, verified downloads and installation
//! of themes and plugins. Every artifact is checked against the SHA-256 of the
//! catalog before anything is written to disk.

use std::path::Path;
use std::time::Duration;
use tersh_core::config::RepoSource;
use tersh_core::netguard;
use tersh_core::plugin::Manifest;
use tersh_core::repo::{self, Catalog, Entry, Kind, Trust};
use tersh_core::theme::Theme;
use tersh_plugin::Store;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("network error: {0}")]
    Net(String),
    #[error("{0}")]
    Core(#[from] tersh_core::Error),
    #[error("{0}")]
    Plugin(#[from] tersh_plugin::Error),
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;

const CATALOG_MAX: u64 = 2 * 1024 * 1024;
const ARTIFACT_MAX: u64 = 64 * 1024 * 1024;

pub fn fetch(url: &str, max: u64) -> Result<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .max_redirects(0)
        .max_redirects_will_error(false)
        .user_agent(concat!("tersh/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut url = url.to_string();
    // Redirects are followed here so that every hop is checked.
    for _ in 0..=3 {
        if !repo::url_allowed(&url) {
            return Err(Error::Invalid(format!("refusing non-HTTPS url {url}")));
        }
        let resp = agent
            .get(&url)
            .call()
            .map_err(|e| Error::Net(e.to_string()))?;
        if resp.status().is_redirection() {
            url = resp
                .headers()
                .get("location")
                .and_then(|l| l.to_str().ok())
                .and_then(|l| netguard::redirect_target(&url, l))
                .ok_or_else(|| Error::Net("redirect without a usable location".into()))?;
            continue;
        }
        return resp
            .into_body()
            .into_with_config()
            .limit(max)
            .read_to_vec()
            .map_err(|e| Error::Net(e.to_string()));
    }
    Err(Error::Net("too many redirects".into()))
}

pub fn fetch_catalog(src: &RepoSource) -> Result<Catalog> {
    let bytes = fetch(&src.url, CATALOG_MAX)?;
    Ok(Catalog::from_json(&String::from_utf8_lossy(&bytes))?)
}

#[derive(Debug, Clone)]
pub struct Offer {
    pub entry: Entry,
    pub source: String,
    pub trust: Trust,
    pub compatible: bool,
    pub installed_version: Option<String>,
    pub update_available: bool,
}

/// Merges every configured repository. A failing source is reported, not fatal.
pub fn browse(
    sources: &[RepoSource],
    tersh_version: &str,
    installed: &[(Kind, String, String)],
) -> (Vec<Offer>, Vec<String>) {
    let (mut offers, mut errors) = (Vec::new(), Vec::new());
    for src in sources {
        match fetch_catalog(src) {
            Ok(cat) => {
                for entry in cat.entries {
                    let inst = installed
                        .iter()
                        .find(|(k, id, _)| *k == entry.kind && *id == entry.id)
                        .map(|(_, _, v)| v.clone());
                    let update = match (&inst, tersh_core::version::Version::parse(&entry.version))
                    {
                        (Some(v), Ok(new)) => tersh_core::version::Version::parse(v)
                            .map(|cur| new > cur)
                            .unwrap_or(false),
                        _ => false,
                    };
                    let compatible = entry.compatible_with(tersh_version).unwrap_or(false);
                    offers.push(Offer {
                        entry,
                        source: src.name.clone(),
                        trust: repo::trust_of(src),
                        compatible,
                        installed_version: inst,
                        update_available: update,
                    });
                }
            }
            Err(e) => errors.push(format!("{}: {e}", src.name)),
        }
    }
    (offers, errors)
}

pub fn download_verified(entry: &Entry) -> Result<Vec<u8>> {
    let data = fetch(&entry.url, ARTIFACT_MAX)?;
    repo::verify(entry, &data)?;
    repo::verify_signature(entry)?;
    Ok(data)
}

pub struct Preview {
    pub description: String,
    /// Plugin permissions requested, or the theme file content.
    pub details: Vec<String>,
}

/// Downloads and inspects an artifact without installing it.
pub fn preview(entry: &Entry) -> Result<Preview> {
    let data = download_verified(entry)?;
    match entry.kind {
        Kind::Theme => {
            let text = String::from_utf8_lossy(&data).into_owned();
            Theme::from_toml(&text)?;
            Ok(Preview {
                description: format!("theme '{}' (validated)", entry.name),
                details: text.lines().map(str::to_string).collect(),
            })
        }
        Kind::Plugin => {
            let m = tersh_plugin::install::preview_archive(&data)?;
            let mut d = vec![
                format!("entry point: {}", m.entry),
                format!("plugin API: {}", m.api),
            ];
            d.extend(m.permissions.iter().map(|p| {
                format!(
                    "permission: {p:?}{}",
                    if p.is_sensitive() {
                        "  (SENSITIVE)"
                    } else {
                        ""
                    }
                )
            }));
            Ok(Preview {
                description: format!("plugin '{}' by {}", m.name, m.author),
                details: d,
            })
        }
    }
}

pub fn install_theme(entry: &Entry, themes_dir: &Path, tersh_version: &str) -> Result<()> {
    if entry.kind != Kind::Theme {
        return Err(Error::Invalid("not a theme".into()));
    }
    let data = download_verified(entry)?;
    let theme = Theme::from_toml(&String::from_utf8_lossy(&data))?;
    theme.check_compat(tersh_version)?;
    std::fs::create_dir_all(themes_dir).map_err(|e| Error::Invalid(e.to_string()))?;
    // File name comes from the validated catalog id, never from the artifact.
    tersh_core::paths::write_private(
        &themes_dir.join(format!("{}.toml", entry.id)),
        theme.to_toml()?.as_bytes(),
    )?;
    Ok(())
}

/// Installs a plugin and remembers its publisher key (kept after uninstall
/// only until the next successful install of the same id).
pub fn install_plugin(entry: &Entry, store: &Store) -> Result<Manifest> {
    let pins = store.dir().join("publishers.toml");
    let mut known: std::collections::BTreeMap<String, String> = std::fs::read_to_string(&pins)
        .ok()
        .and_then(|s| toml::from_str(&s).ok())
        .unwrap_or_default();
    let pinned = store.get(&entry.id).and_then(|_| known.get(&entry.id));
    repo::check_publisher(pinned.map(String::as_str), entry)?;
    let manifest = install_unpinned(entry, store)?;
    if entry.publisher.is_empty() {
        known.remove(&entry.id);
    } else {
        known.insert(entry.id.clone(), entry.publisher.clone());
    }
    let text = toml::to_string(&known).map_err(|e| Error::Invalid(e.to_string()))?;
    std::fs::write(&pins, text).map_err(|e| Error::Invalid(e.to_string()))?;
    Ok(manifest)
}

fn install_unpinned(entry: &Entry, store: &Store) -> Result<Manifest> {
    if entry.kind != Kind::Plugin {
        return Err(Error::Invalid("not a plugin".into()));
    }
    let data = download_verified(entry)?;
    let m = tersh_plugin::install::install_archive(store, &data)?;
    if m.id != entry.id {
        store.uninstall(&m.id)?;
        return Err(Error::Invalid(format!(
            "archive contains plugin '{}' but the catalog announced '{}'",
            m.id, entry.id
        )));
    }
    Ok(m)
}

pub fn installed_themes(themes_dir: &Path) -> Vec<(String, String)> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir(themes_dir) {
        for e in rd.flatten() {
            if let Some(id) = e
                .path()
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string)
            {
                if let Ok(t) = Theme::load(&e.path()) {
                    v.push((id, t.version));
                }
            }
        }
    }
    v
}

pub fn uninstall_theme(id: &str, themes_dir: &Path) -> Result<()> {
    if id.is_empty() || id.contains(['/', '\\', '.']) {
        return Err(Error::Invalid("invalid theme id".into()));
    }
    std::fs::remove_file(themes_dir.join(format!("{id}.toml")))
        .map_err(|e| Error::Invalid(e.to_string()))
}

pub fn export_theme(name: &str, themes_dir: &Path, dest: &Path) -> Result<()> {
    let t = Theme::find(name, themes_dir);
    std::fs::write(dest, t.to_toml()?).map_err(|e| Error::Invalid(e.to_string()))
}

/// Imports a theme file after validation; returns the theme name.
pub fn import_theme(src: &Path, themes_dir: &Path, tersh_version: &str) -> Result<String> {
    let t = Theme::load(src)?;
    t.check_compat(tersh_version)?;
    std::fs::create_dir_all(themes_dir).map_err(|e| Error::Invalid(e.to_string()))?;
    let file = t.name.to_lowercase().replace(' ', "-");
    tersh_core::paths::write_private(
        &themes_dir.join(format!("{file}.toml")),
        t.to_toml()?.as_bytes(),
    )?;
    Ok(t.name)
}

/// HTTPS anywhere; plain HTTP only towards this machine or private network addresses.
pub fn http_url_ok(url: &str) -> bool {
    let Some(u) = netguard::parse(url) else {
        return false;
    };
    if netguard::is_forbidden_host(&u.host) {
        return false;
    }
    u.https
        || u.host == "localhost"
        || u.host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| tersh_core::discovery::is_private(&ip))
}

/// A harmless-looking name may point at a forbidden address.
fn resolves_to_forbidden(host: &str) -> bool {
    use std::net::ToSocketAddrs;
    (host, 443)
        .to_socket_addrs()
        .is_ok_and(|mut a| a.any(|a| netguard::is_forbidden_ip(&a.ip())))
}

pub struct HttpReply {
    pub status: u16,
    pub body: String,
}

/// An HTTP request made on behalf of a plugin: limited methods, sizes and time.
pub fn http_request(
    method: &str,
    url: &str,
    headers: &std::collections::BTreeMap<String, String>,
    body: Option<&str>,
    timeout_secs: u64,
) -> Result<HttpReply> {
    if !http_url_ok(url) {
        return Err(Error::Invalid(
            "only https is allowed (plain http only for localhost and private addresses)".into(),
        ));
    }
    if netguard::parse(url).is_some_and(|u| resolves_to_forbidden(&u.host)) {
        return Err(Error::Invalid("this address is not allowed".into()));
    }
    if body.is_some_and(|b| b.len() > 1024 * 1024) {
        return Err(Error::Invalid("request body is larger than 1 MB".into()));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_secs.clamp(1, 300))))
        // A redirect is returned to the plugin, never followed for it.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .user_agent(concat!("tersh/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let resp = match method.to_uppercase().as_str() {
        "GET" => {
            let mut r = agent.get(url);
            for (k, v) in headers {
                r = r.header(k, v);
            }
            r.call()
        }
        "POST" => {
            let mut r = agent.post(url);
            for (k, v) in headers {
                r = r.header(k, v);
            }
            r.send(body.unwrap_or(""))
        }
        _ => return Err(Error::Invalid("method must be GET or POST".into())),
    }
    .map_err(|e| Error::Net(e.to_string()))?;
    let status = resp.status().as_u16();
    let bytes = resp
        .into_body()
        .into_with_config()
        .limit(4 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| Error::Net(e.to_string()))?;
    Ok(HttpReply {
        status,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Tiny HTTP server answering fixed bodies per path.
    fn serve(routes: Vec<(&'static str, Vec<u8>)>) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let mut s = s;
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let body = routes
                    .iter()
                    .find(|(p, _)| *p == path)
                    .map(|(_, b)| b.clone());
                let head = if body.is_some() {
                    "200 OK"
                } else {
                    "404 Not Found"
                };
                let body = body.unwrap_or_default();
                let _ = write!(
                    s,
                    "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(&body);
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    fn theme_text(name: &str) -> String {
        let mut t = Theme::builtin().remove(0);
        t.name = name.into();
        t.to_toml().unwrap()
    }

    #[test]
    fn disguised_and_metadata_addresses_are_refused() {
        for u in [
            "http://127.0.0.1:80@evil.example/",
            "http://127.0.0.1.evil.example/",
            "https://169.254.169.254/latest/meta-data/",
            "http://metadata.google.internal/",
        ] {
            assert!(!http_url_ok(u), "{u}");
        }
        assert!(http_url_ok("http://192.168.1.2:11434/api"));
    }

    #[test]
    fn a_redirect_to_plain_http_elsewhere_is_refused() {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let mut b = [0u8; 2048];
                let _ = c.read(&mut b);
                let _ = c.write_all(b"HTTP/1.1 302 Found\r\nLocation: http://evil.example/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        });
        let e = fetch(&base, 100).unwrap_err().to_string();
        assert!(e.contains("refusing"), "{e}");
    }

    #[test]
    fn browse_install_update_and_tamper() {
        let theme = theme_text("nord");
        let sha = repo::sha256_hex(theme.as_bytes());
        let tmp_base = serve(vec![("/nord.toml", theme.clone().into_bytes())]);
        let catalog = format!(
            r#"{{"entries":[{{"id":"nord","kind":"theme","name":"Nord","version":"1.2.0","tersh":">=1.0.0,<2.0.0","url":"{tmp_base}/nord.toml","sha256":"{sha}"}},{{"id":"evil","kind":"theme","name":"Evil","version":"1.0.0","url":"{tmp_base}/nord.toml","sha256":"{}"}}]}}"#,
            "0".repeat(64)
        );
        let cat_base = serve(vec![("/index.json", catalog.into_bytes())]);
        let src = RepoSource {
            name: "local".into(),
            url: format!("{cat_base}/index.json"),
            official: false,
        };
        let dir = tempfile::tempdir().unwrap();

        let (offers, errors) = browse(
            std::slice::from_ref(&src),
            "1.0.1",
            &[(Kind::Theme, "nord".into(), "1.0.0".into())],
        );
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(offers.len(), 2);
        assert_eq!(offers[0].trust, Trust::Unverified);
        assert!(offers[0].update_available && offers[0].compatible);

        let p = preview(&offers[0].entry).unwrap();
        assert!(p.details.iter().any(|l| l.contains("accent")));
        install_theme(&offers[0].entry, dir.path(), "1.0.1").unwrap();
        assert_eq!(installed_themes(dir.path()).len(), 1);
        // Hash mismatch: nothing is written.
        let err = install_theme(&offers[1].entry, dir.path(), "1.0.1").unwrap_err();
        assert!(err.to_string().contains("integrity"), "{err}");
        assert!(!dir.path().join("evil.toml").exists());
        uninstall_theme("nord", dir.path()).unwrap();
        assert!(installed_themes(dir.path()).is_empty());
        assert!(uninstall_theme("../x", dir.path()).is_err());
    }

    #[test]
    fn http_policy_and_roundtrip() {
        assert!(http_url_ok("https://api.example.com/v1"));
        for ok in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:8080/x",
            "http://192.168.1.20:1234",
            "http://[::1]:80/",
        ] {
            assert!(http_url_ok(ok), "{ok}");
        }
        for bad in [
            "http://example.com",
            "http://8.8.8.8/",
            "ftp://x",
            "file:///etc/passwd",
            "http://evil.localhost.example.com",
        ] {
            assert!(!http_url_ok(bad), "{bad}");
        }
        let base = serve(vec![("/ok", b"pong".to_vec())]);
        let r = http_request("GET", &format!("{base}/ok"), &Default::default(), None, 5).unwrap();
        assert_eq!((r.status, r.body.as_str()), (200, "pong"));
        let r = http_request(
            "GET",
            &format!("{base}/missing"),
            &Default::default(),
            None,
            5,
        )
        .unwrap();
        assert_eq!(r.status, 404, "error statuses are returned, not raised");
        assert!(http_request(
            "DELETE",
            &format!("{base}/ok"),
            &Default::default(),
            None,
            5
        )
        .is_err());
    }

    #[test]
    fn failing_source_is_reported_not_fatal() {
        let ok = serve(vec![("/index.json", br#"{"entries":[]}"#.to_vec())]);
        let srcs = [
            RepoSource {
                name: "dead".into(),
                url: "http://127.0.0.1:1/index.json".into(),
                official: false,
            },
            RepoSource {
                name: "ok".into(),
                url: format!("{ok}/index.json"),
                official: false,
            },
            RepoSource {
                name: "plain-http".into(),
                url: "http://example.org/index.json".into(),
                official: false,
            },
        ];
        let (offers, errors) = browse(&srcs, "1.0.0", &[]);
        assert!(offers.is_empty());
        assert_eq!(errors.len(), 2);
    }

    #[test]
    fn theme_import_export() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("x.toml");
        export_theme("tersh-dark", d.path(), &f).unwrap();
        let dest = d.path().join("themes");
        assert_eq!(import_theme(&f, &dest, "1.0.0").unwrap(), "tersh-dark");
        std::fs::write(&f, "garbage").unwrap();
        assert!(import_theme(&f, &dest, "1.0.0").is_err());
    }
}
