//! Minimal `MAJOR.MINOR.PATCH` version handling (no pre-release tags).

use crate::{Error, Result};
use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version(pub u64, pub u64, pub u64);

impl Version {
    pub fn parse(s: &str) -> Result<Self> {
        let s = s.trim().trim_start_matches('v');
        let parts: Vec<&str> = s.split('.').collect();
        if parts.len() != 3 {
            return Err(Error::Invalid(format!("bad version '{s}'")));
        }
        let n = |p: &str| {
            p.parse::<u64>()
                .map_err(|_| Error::Invalid(format!("bad version '{s}'")))
        };
        Ok(Version(n(parts[0])?, n(parts[1])?, n(parts[2])?))
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Version {
    fn cmp(&self, o: &Self) -> Ordering {
        (self.0, self.1, self.2).cmp(&(o.0, o.1, o.2))
    }
}
impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Supports `>=X.Y.Z`, `<=X.Y.Z`, `>X.Y.Z`, `<X.Y.Z`, `=X.Y.Z`, `X.Y.Z`
/// and comma separated combinations (e.g. `>=1.0.0,<2.0.0`).
pub fn satisfies(version: &str, req: &str) -> Result<bool> {
    let v = Version::parse(version)?;
    for clause in req.split(',').map(str::trim).filter(|c| !c.is_empty()) {
        let (op, rest) = ["<=", ">=", "<", ">", "="]
            .iter()
            .find_map(|op| clause.strip_prefix(op).map(|r| (*op, r)))
            .unwrap_or(("=", clause));
        let r = Version::parse(rest)?;
        let ok = match op {
            "<=" => v <= r,
            ">=" => v >= r,
            "<" => v < r,
            ">" => v > r,
            _ => v == r,
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordering_is_numeric() {
        assert!(Version::parse("1.0.10").unwrap() > Version::parse("1.0.9").unwrap());
    }
    #[test]
    fn ranges() {
        assert!(satisfies("1.2.0", ">=1.0.0,<2.0.0").unwrap());
        assert!(!satisfies("2.0.0", ">=1.0.0,<2.0.0").unwrap());
        assert!(satisfies("v1.0.0", "1.0.0").unwrap());
    }
    #[test]
    fn rejects_garbage() {
        assert!(Version::parse("1.0").is_err());
        assert!(satisfies("1.0.0", ">=x").is_err());
    }
}
