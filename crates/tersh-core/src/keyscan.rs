//! Detection of SSH private key files in a folder (usually `~/.ssh`), with
//! what a user needs to choose one: algorithm, whether it is protected by a
//! passphrase, companion `.pub` / certificate files and risky permissions.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encrypted {
    Yes,
    No,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyInfo {
    pub path: PathBuf,
    pub name: String,
    pub algo: String,
    pub encrypted: Encrypted,
    pub has_pub: bool,
    pub cert: Option<PathBuf>,
    /// Readable by group/others (Unix only): OpenSSH itself would refuse the key.
    pub loose_permissions: bool,
}

pub fn expand_home(s: &str) -> PathBuf {
    let home = || std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    if s == "~" {
        if let Some(h) = home() {
            return PathBuf::from(h);
        }
    }
    if let Some(rest) = s.strip_prefix("~/").or_else(|| s.strip_prefix("~\\")) {
        if let Some(h) = home() {
            return Path::new(&h).join(rest);
        }
    }
    PathBuf::from(s)
}

pub fn default_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|h| Path::new(&h).join(".ssh"))
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn read_string<'a>(b: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    let len = u32::from_be_bytes(b.get(*pos..*pos + 4)?.try_into().ok()?) as usize;
    *pos += 4;
    let s = b.get(*pos..*pos + len)?;
    *pos += len;
    Some(s)
}

/// Returns (cipher name, public key algorithm) from an OpenSSH-format key body.
fn openssh_header(body: &str) -> Option<(String, String)> {
    let raw = b64_decode(body)?;
    let magic = b"openssh-key-v1\0";
    if !raw.starts_with(magic) {
        return None;
    }
    let mut pos = magic.len();
    let cipher = String::from_utf8_lossy(read_string(&raw, &mut pos)?).into_owned();
    read_string(&raw, &mut pos)?; // kdf name
    read_string(&raw, &mut pos)?; // kdf options
    pos += 4; // number of keys
    let blob = read_string(&raw, &mut pos)?;
    let mut p2 = 0;
    let algo = String::from_utf8_lossy(read_string(blob, &mut p2)?).into_owned();
    Some((cipher, algo))
}

pub fn inspect(path: &Path) -> Option<KeyInfo> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 64 * 1024 {
        return None;
    }
    let text = String::from_utf8(std::fs::read(path).ok()?).ok()?;
    let first = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let label = first.strip_prefix("-----BEGIN ")?.strip_suffix("-----")?;
    if !label.ends_with("PRIVATE KEY") {
        return None;
    }
    let (encrypted, mut algo) = match label {
        "OPENSSH PRIVATE KEY" => {
            let body: String = text.lines().filter(|l| !l.starts_with("-----")).collect();
            match openssh_header(&body) {
                Some((cipher, algo)) => (
                    if cipher == "none" {
                        Encrypted::No
                    } else {
                        Encrypted::Yes
                    },
                    algo,
                ),
                None => (Encrypted::Unknown, "unknown".into()),
            }
        }
        "RSA PRIVATE KEY" => (
            if text.contains("ENCRYPTED") {
                Encrypted::Yes
            } else {
                Encrypted::No
            },
            "ssh-rsa".into(),
        ),
        "EC PRIVATE KEY" => (
            if text.contains("ENCRYPTED") {
                Encrypted::Yes
            } else {
                Encrypted::No
            },
            "ecdsa".into(),
        ),
        "DSA PRIVATE KEY" => (
            if text.contains("ENCRYPTED") {
                Encrypted::Yes
            } else {
                Encrypted::No
            },
            "ssh-dss".into(),
        ),
        "ENCRYPTED PRIVATE KEY" => (Encrypted::Yes, "unknown".into()),
        _ => (Encrypted::No, "unknown".into()),
    };
    let with_ext = |ext: &str| {
        let mut s = path.as_os_str().to_os_string();
        s.push(ext);
        PathBuf::from(s)
    };
    let pubf = with_ext(".pub");
    let has_pub = pubf.is_file();
    if has_pub {
        if let Some(a) = std::fs::read_to_string(&pubf)
            .ok()
            .and_then(|t| t.split_whitespace().next().map(str::to_string))
        {
            algo = a;
        }
    }
    let cert = Some(with_ext("-cert.pub")).filter(|c| c.is_file());
    #[cfg(unix)]
    let loose_permissions = {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o077 != 0
    };
    #[cfg(not(unix))]
    let loose_permissions = false;
    Some(KeyInfo {
        path: path.to_path_buf(),
        name: path.file_name()?.to_string_lossy().into_owned(),
        algo,
        encrypted,
        has_pub,
        cert,
        loose_permissions,
    })
}

pub fn scan_dir(dir: &Path) -> Vec<KeyInfo> {
    let mut v: Vec<KeyInfo> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let skip = name.ends_with(".pub")
                || name.starts_with("known_hosts")
                || name.starts_with("authorized_keys")
                || name == "config";
            if skip {
                None
            } else {
                inspect(&e.path())
            }
        })
        .collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(data: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut o = String::new();
        for c in data.chunks(3) {
            let n = (c[0] as u32) << 16
                | (*c.get(1).unwrap_or(&0) as u32) << 8
                | *c.get(2).unwrap_or(&0) as u32;
            o.push(T[(n >> 18) as usize & 63] as char);
            o.push(T[(n >> 12) as usize & 63] as char);
            o.push(if c.len() > 1 {
                T[(n >> 6) as usize & 63] as char
            } else {
                '='
            });
            o.push(if c.len() > 2 {
                T[n as usize & 63] as char
            } else {
                '='
            });
        }
        o
    }

    fn s(b: &mut Vec<u8>, d: &[u8]) {
        b.extend((d.len() as u32).to_be_bytes());
        b.extend(d);
    }

    fn openssh_key(cipher: &str) -> String {
        let mut blob = Vec::new();
        s(&mut blob, b"ssh-ed25519");
        s(&mut blob, &[7u8; 32]);
        let mut raw = b"openssh-key-v1\0".to_vec();
        s(&mut raw, cipher.as_bytes());
        s(&mut raw, if cipher == "none" { b"none" } else { b"bcrypt" });
        s(&mut raw, b"");
        raw.extend(1u32.to_be_bytes());
        s(&mut raw, &blob);
        s(&mut raw, b"private-part");
        format!(
            "-----BEGIN OPENSSH PRIVATE KEY-----\n{}\n-----END OPENSSH PRIVATE KEY-----\n",
            b64(&raw)
        )
    }

    #[test]
    fn detects_keys_and_ignores_the_rest() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("id_plain"), openssh_key("none")).unwrap();
        std::fs::write(d.path().join("id_locked"), openssh_key("aes256-ctr")).unwrap();
        std::fs::write(d.path().join("id_locked.pub"), "ssh-ed25519 AAAA comment\n").unwrap();
        std::fs::write(d.path().join("id_locked-cert.pub"), "x").unwrap();
        std::fs::write(d.path().join("old_rsa"), "-----BEGIN RSA PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\nabc\n-----END RSA PRIVATE KEY-----\n").unwrap();
        std::fs::write(d.path().join("known_hosts"), "host ssh-ed25519 AAAA\n").unwrap();
        std::fs::write(d.path().join("config"), "Host x\n").unwrap();
        std::fs::write(d.path().join("notes.txt"), "hello").unwrap();
        let keys = scan_dir(d.path());
        let names: Vec<&str> = keys.iter().map(|k| k.name.as_str()).collect();
        assert_eq!(names, vec!["id_locked", "id_plain", "old_rsa"]);
        assert_eq!(keys[0].encrypted, Encrypted::Yes);
        assert!(keys[0].has_pub && keys[0].cert.is_some());
        assert_eq!(keys[1].encrypted, Encrypted::No);
        assert_eq!(keys[1].algo, "ssh-ed25519");
        assert_eq!(keys[2].encrypted, Encrypted::Yes);
        assert_eq!(keys[2].algo, "ssh-rsa");
    }

    #[test]
    fn rejects_non_keys_and_garbage() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("x");
        std::fs::write(
            &f,
            "-----BEGIN CERTIFICATE-----\nabc\n-----END CERTIFICATE-----\n",
        )
        .unwrap();
        assert!(inspect(&f).is_none());
        std::fs::write(&f, [0xffu8, 0xfe, 0x00]).unwrap();
        assert!(inspect(&f).is_none());
        assert!(inspect(&d.path().join("missing")).is_none());
        assert!(scan_dir(&d.path().join("missing")).is_empty());
    }

    #[test]
    fn base64_decoder() {
        assert_eq!(b64_decode("Zm9vYmFy").unwrap(), b"foobar");
        assert_eq!(b64_decode("Zg==").unwrap(), b"f");
        assert!(b64_decode("!!!").is_none());
    }
}
