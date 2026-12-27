//! Documentation embedded in the binary: opened from the command palette.

pub const TOPICS: &[(&str, &str)] = &[
    (
        "Getting started",
        include_str!("../../../docs/guide/01-getting-started.md"),
    ),
    (
        "Servers and authentication",
        include_str!("../../../docs/guide/02-servers-and-auth.md"),
    ),
    (
        "Dashboard and monitoring",
        include_str!("../../../docs/guide/03-dashboard.md"),
    ),
    (
        "SFTP explorer",
        include_str!("../../../docs/guide/04-sftp.md"),
    ),
    (
        "Fleet, sync, tunnels, audit and backups",
        include_str!("../../../docs/guide/11-advanced.md"),
    ),
    (
        "Admin, Docker and services",
        include_str!("../../../docs/guide/05-admin-and-docker.md"),
    ),
    (
        "Plugins: how to use them",
        include_str!("../../../docs/guide/06-plugins.md"),
    ),
    (
        "Themes and the theme maker",
        include_str!("../../../docs/guide/07-themes.md"),
    ),
    ("AI chat", include_str!("../../../docs/guide/08-ai-chat.md")),
    (
        "Tersh agent and discovery",
        include_str!("../../../docs/guide/09-agent.md"),
    ),
    (
        "Plugin API for developers",
        include_str!("../../../docs/guide/10-plugin-api.md"),
    ),
];

/// Word-wraps text to `width` columns, keeping blank lines and indentation of list items.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.chars().count() <= width {
            out.push(line.to_string());
            continue;
        }
        let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
        let mut cur = String::new();
        for word in line.split_whitespace() {
            if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > width {
                out.push(std::mem::take(&mut cur));
            }
            if cur.is_empty() {
                cur = format!("{indent}{word}");
            } else {
                cur.push(' ');
                cur.push_str(word);
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_and_keeps_structure() {
        let w = wrap(
            "short\n\n  - a very long list item that must wrap onto several lines",
            20,
        );
        assert_eq!(w[0], "short");
        assert_eq!(w[1], "");
        assert!(w
            .iter()
            .skip(2)
            .all(|l| l.chars().count() <= 22 && l.starts_with("  ")));
        assert!(w.len() >= 4);
    }

    #[test]
    fn every_topic_has_content() {
        for (title, text) in TOPICS {
            assert!(text.len() > 200, "{title} is too short");
        }
    }
}
