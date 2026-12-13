//! Security audit of the active server (read-only checks, no privileges needed).

use crate::common::{register, StaticUi};
use crate::sdk::{self, Event};
use std::time::Duration;

const SCRIPT: &str = r#"echo '== SSH daemon configuration'; for k in PermitRootLogin PasswordAuthentication PubkeyAuthentication X11Forwarding Port; do v=$(grep -iE "^[[:space:]]*$k[[:space:]]" /etc/ssh/sshd_config /etc/ssh/sshd_config.d/*.conf 2>/dev/null | tail -n 1 | awk '{print $NF}'); echo "$k: ${v:-default}"; done; echo; echo '== Accounts with UID 0'; awk -F: '$3==0{print "uid0: " $1}' /etc/passwd; echo; echo '== Listening TCP ports'; ss -ltn 2>/dev/null | awk 'NR>1{print "listen: " $4}' | sort -u | head -n 30; echo; echo '== Firewall tooling'; command -v nft >/dev/null 2>&1 && echo 'nftables present'; command -v firewall-cmd >/dev/null 2>&1 && echo 'firewalld present'; [ -d /etc/ufw ] && echo 'uncomplicated-firewall config present'; true; echo; echo '== Last logins'; last -n 8 2>&1; echo; if [ -f /var/run/reboot-required ]; then echo 'flag: restart needed'; fi"#;

/// Turns the raw report into a list of findings (pure, tested).
pub fn analyze(report: &str) -> Vec<String> {
    let mut f = Vec::new();
    let mut ports = 0;
    let mut extra_uid0 = Vec::new();
    for line in report.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("PermitRootLogin: ") {
            match v {
                "yes" => f.push("⚠ root can log in over SSH (PermitRootLogin yes)".to_string()),
                "default" => f.push(
                    "ℹ PermitRootLogin not set explicitly: check your OpenSSH default".into(),
                ),
                _ => f.push("✔ root login restricted (PermitRootLogin ".to_string() + v + ")"),
            }
        } else if let Some(v) = line.strip_prefix("PasswordAuthentication: ") {
            match v {
                "yes" => f.push("⚠ password login is enabled: prefer keys and disable passwords".into()),
                "default" => f.push("ℹ PasswordAuthentication not set explicitly: OpenSSH allows passwords by default".into()),
                _ => f.push("✔ password login disabled".into()),
            }
        } else if let Some(v) = line.strip_prefix("PubkeyAuthentication: ") {
            if v == "no" {
                f.push("⚠ key login is disabled (PubkeyAuthentication no)".into());
            }
        } else if let Some(v) = line.strip_prefix("X11Forwarding: ") {
            if v == "yes" {
                f.push("ℹ X11 forwarding is enabled".into());
            }
        } else if let Some(v) = line.strip_prefix("Port: ") {
            if v == "default" || v == "22" {
                f.push("ℹ SSH listens on the standard port 22".into());
            }
        } else if let Some(v) = line.strip_prefix("uid0: ") {
            if v != "root" {
                extra_uid0.push(v.to_string());
            }
        } else if line.starts_with("listen: ") {
            ports += 1;
        } else if line.starts_with("flag: restart needed") {
            f.push("⚠ a restart is pending (updates installed)".into());
        }
    }
    if !extra_uid0.is_empty() {
        f.push(format!(
            "⚠ other accounts have UID 0: {}",
            extra_uid0.join(", ")
        ));
    }
    if ports > 0 {
        f.push(format!(
            "ℹ {ports} distinct listening TCP endpoints: review them in the report below"
        ));
    }
    if f.is_empty() {
        f.push("no finding (the server may not expose the expected files)".into());
    }
    f
}

fn audit(h: &mut sdk::Host, ev: &Event) {
    let (Some(id), name) = (
        ev.data["server_id"].as_str(),
        ev.data["server_name"].as_str().unwrap_or("server"),
    ) else {
        h.notify("Connect to a server first, then run the audit again");
        return;
    };
    match h.exec(id, SCRIPT) {
        Ok(r) => {
            let out = r.combined();
            let text = format!("FINDINGS\n{}\n\nREPORT\n{}", analyze(&out).join("\n"), out);
            h.show_text(&format!("Security audit — {name}"), &text);
        }
        Err(e) if e == "closed" => {}
        Err(e) => h.notify(&format!("audit: {e}")),
    }
}

pub fn ui() -> StaticUi {
    StaticUi::commands(&[("audit", "Security audit of the active server")])
}

pub fn run() -> Result<(), String> {
    let mut h = sdk::connect("security-audit")?;
    register(&mut h, &ui())?;
    loop {
        let Some(ev) = h.next_event(Duration::from_secs(3600))? else {
            continue;
        };
        if ev.name == "command" {
            audit(&mut h, &ev);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_risky_settings() {
        let f = analyze("PermitRootLogin: yes\nPasswordAuthentication: yes\nuid0: root\nuid0: toor\nlisten: 0.0.0.0:22\nlisten: 0.0.0.0:80\n");
        let all = f.join("|");
        assert!(
            all.contains("root can log in")
                && all.contains("password login is enabled")
                && all.contains("toor")
                && all.contains("2 distinct")
        );
    }

    #[test]
    fn good_configuration_has_no_warning() {
        let f = analyze("PermitRootLogin: no\nPasswordAuthentication: no\nPubkeyAuthentication: yes\nPort: 2222\nuid0: root\n");
        assert!(f.iter().all(|l| !l.starts_with('⚠')), "{f:?}");
    }

    #[test]
    fn script_passes_the_guard() {
        assert!(!tersh_core::admin::is_dangerous(SCRIPT));
    }
}
