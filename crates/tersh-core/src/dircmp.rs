//! Folder comparison on listings (local or remote).

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diff {
    pub only_left: Vec<String>,
    pub only_right: Vec<String>,
    /// Same name but different size, or file vs directory.
    pub different: Vec<String>,
    pub same: Vec<String>,
}

pub fn compare(left: &[Item], right: &[Item]) -> Diff {
    let l: BTreeMap<&str, &Item> = left.iter().map(|i| (i.name.as_str(), i)).collect();
    let r: BTreeMap<&str, &Item> = right.iter().map(|i| (i.name.as_str(), i)).collect();
    let mut d = Diff::default();
    for (n, a) in &l {
        match r.get(n) {
            None => d.only_left.push(n.to_string()),
            Some(b) if a.is_dir != b.is_dir || (!a.is_dir && a.size != b.size) => {
                d.different.push(n.to_string())
            }
            Some(_) => d.same.push(n.to_string()),
        }
    }
    for n in r.keys() {
        if !l.contains_key(n) {
            d.only_right.push(n.to_string());
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn it(n: &str, d: bool, s: u64) -> Item {
        Item {
            name: n.into(),
            is_dir: d,
            size: s,
        }
    }

    #[test]
    fn classifies() {
        let l = [
            it("a", false, 1),
            it("b", false, 2),
            it("c", true, 0),
            it("only-l", false, 1),
        ];
        let r = [
            it("a", false, 1),
            it("b", false, 3),
            it("c", false, 0),
            it("only-r", false, 5),
        ];
        let d = compare(&l, &r);
        assert_eq!(d.same, vec!["a"]);
        assert_eq!(d.different, vec!["b", "c"]);
        assert_eq!(d.only_left, vec!["only-l"]);
        assert_eq!(d.only_right, vec!["only-r"]);
    }
}
