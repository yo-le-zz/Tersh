//! Which web addresses Tersh agrees to contact.

use std::net::IpAddr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url<'a> {
    pub https: bool,
    /// Host without brackets or port, lowercase.
    pub host: String,
    pub origin: &'a str,
}

/// Parses `http(s)://host[:port]...`. Credentials in the address, backslashes,
/// spaces and control characters are refused: they make the real target ambiguous.
pub fn parse(url: &str) -> Option<Url<'_>> {
    if url.chars().any(|c| c.is_control() || c == ' ' || c == '\\') {
        return None;
    }
    let (https, rest) = match url.strip_prefix("https://") {
        Some(r) => (true, r),
        None => (false, url.strip_prefix("http://")?),
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return None;
    }
    let (host, port) = match authority.strip_prefix('[') {
        Some(h) => {
            let (h, after) = h.split_once(']')?;
            (
                h,
                after.strip_prefix(':').or(after.is_empty().then_some(""))?,
            )
        }
        None => authority.split_once(':').unwrap_or((authority, "")),
    };
    if host.is_empty() || !(port.is_empty() || port.parse::<u16>().is_ok()) {
        return None;
    }
    let origin_len = url.len() - rest.len() + authority.len();
    Some(Url {
        https,
        host: host.trim_end_matches('.').to_ascii_lowercase(),
        origin: &url[..origin_len],
    })
}

pub fn is_loopback_host(host: &str) -> bool {
    host == "localhost" || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Addresses nothing should ever reach on someone's behalf: cloud metadata
/// services (which hand out credentials), link-local, multicast and "any".
pub fn is_forbidden_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            v.is_link_local()
                || v.is_multicast()
                || v.is_broadcast()
                || v.octets()[0] == 0
                || v.octets() == [100, 100, 100, 200]
        }
        IpAddr::V6(v) => {
            v.to_ipv4_mapped()
                .is_some_and(|m| is_forbidden_ip(&IpAddr::V4(m)))
                || v.is_multicast()
                || v.is_unspecified()
                || (v.segments()[0] & 0xffc0) == 0xfe80
                || v.segments() == [0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x254]
        }
    }
}

pub fn is_forbidden_host(host: &str) -> bool {
    host == "metadata.google.internal"
        || host == "metadata"
        || host.parse::<IpAddr>().is_ok_and(|ip| is_forbidden_ip(&ip))
}

/// Resolves a `Location` header against the address that returned it.
pub fn redirect_target(base: &str, location: &str) -> Option<String> {
    let u = parse(base)?;
    if location.starts_with("https://") || location.starts_with("http://") {
        return Some(location.to_string());
    }
    if let Some(rest) = location.strip_prefix("//") {
        let scheme = if u.https { "https" } else { "http" };
        return Some(format!("{scheme}://{rest}"));
    }
    if location.starts_with('/') {
        return Some(format!("{}{location}", u.origin));
    }
    let path = base[u.origin.len()..]
        .split(['?', '#'])
        .next()
        .unwrap_or("");
    let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
    Some(format!("{}{dir}/{location}", u.origin))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiguous_addresses_are_refused() {
        assert!(parse("http://127.0.0.1:80@evil.example/").is_none());
        assert!(parse("https://a\\@b/").is_none());
        assert!(parse("ftp://x/").is_none());
        assert_eq!(
            parse("http://127.0.0.1.evil.example/").unwrap().host,
            "127.0.0.1.evil.example"
        );
        assert!(!is_loopback_host("127.0.0.1.evil.example"));
        assert_eq!(parse("http://[::1]:8/x").unwrap().host, "::1");
    }

    #[test]
    fn metadata_services_are_forbidden() {
        for h in [
            "169.254.169.254",
            "fd00:ec2::254",
            "::ffff:169.254.169.254",
            "0.0.0.0",
            "metadata.google.internal",
        ] {
            assert!(is_forbidden_host(h), "{h}");
        }
        assert!(!is_forbidden_host("192.168.1.1") && !is_forbidden_host("example.com"));
    }

    #[test]
    fn redirects_are_resolved() {
        let base = "https://a.example/x/y?q=/z";
        assert_eq!(redirect_target(base, "/n").unwrap(), "https://a.example/n");
        assert_eq!(redirect_target(base, "n").unwrap(), "https://a.example/x/n");
        assert_eq!(
            redirect_target(base, "//b.example/").unwrap(),
            "https://b.example/"
        );
    }
}
