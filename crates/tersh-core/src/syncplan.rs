//! What a one-way folder synchronisation has to do.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meta {
    pub size: u64,
    pub mtime: u64,
}

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    /// Missing at the destination.
    pub new: Vec<String>,
    /// Different size, or newer at the source.
    pub changed: Vec<String>,
    /// Only at the destination; removed by a mirror.
    pub extra: Vec<String>,
    pub same: usize,
    pub bytes: u64,
}

/// Both sides are keyed by relative path with `/` separators.
pub fn plan(source: &BTreeMap<String, Meta>, dest: &BTreeMap<String, Meta>) -> Plan {
    let mut p = Plan::default();
    for (rel, s) in source {
        match dest.get(rel) {
            None => p.new.push(rel.clone()),
            Some(d) if d.size != s.size || s.mtime > d.mtime + 2 => p.changed.push(rel.clone()),
            Some(_) => {
                p.same += 1;
                continue;
            }
        }
        p.bytes += s.size;
    }
    p.extra = dest
        .keys()
        .filter(|k| !source.contains_key(*k))
        .cloned()
        .collect();
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_every_file() {
        let m = |size, mtime| Meta { size, mtime };
        let map = |v: &[(&str, Meta)]| {
            v.iter()
                .map(|(k, m)| (k.to_string(), *m))
                .collect::<BTreeMap<_, _>>()
        };
        let p = plan(
            &map(&[
                ("new", m(1, 1)),
                ("size", m(2, 1)),
                ("newer", m(1, 9)),
                ("same", m(1, 1)),
            ]),
            &map(&[
                ("size", m(3, 1)),
                ("newer", m(1, 1)),
                ("same", m(1, 5)),
                ("old", m(1, 1)),
            ]),
        );
        assert_eq!(p.new, ["new"]);
        assert_eq!(p.changed, ["newer", "size"]);
        assert_eq!(p.extra, ["old"]);
        assert_eq!((p.same, p.bytes), (1, 4));
    }
}
