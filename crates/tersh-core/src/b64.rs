//! Minimal base64 (standard alphabet) used for key fingerprints and secrets.

const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn encode(data: &[u8], pad: bool) -> String {
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        if c.len() > 1 {
            out.push(T[(n >> 6) as usize & 63] as char);
        } else if pad {
            out.push('=');
        }
        if c.len() > 2 {
            out.push(T[n as usize & 63] as char);
        } else if pad {
            out.push('=');
        }
    }
    out
}

pub fn decode(s: &str) -> Option<Vec<u8>> {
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

/// OpenSSH style fingerprint (`SHA256:...`) of a public key line such as `ssh-ed25519 AAAA... comment`.
pub fn pubkey_fingerprint(line: &str) -> Option<String> {
    use sha2::{Digest, Sha256};
    let blob = decode(line.split_whitespace().nth(1)?)?;
    Some(format!("SHA256:{}", encode(&Sha256::digest(&blob), false)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_vectors() {
        assert_eq!(encode(b"foobar", true), "Zm9vYmFy");
        assert_eq!(encode(b"fo", true), "Zm8=");
        assert_eq!(encode(b"fo", false), "Zm8");
        assert_eq!(decode("Zm9vYmFy").unwrap(), b"foobar");
        assert!(decode("!!").is_none());
    }

    #[test]
    fn fingerprint_shape() {
        let f = pubkey_fingerprint(
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA test",
        )
        .unwrap();
        assert!(f.starts_with("SHA256:") && f.len() == 7 + 43);
        assert!(pubkey_fingerprint("garbage").is_none());
    }
}
