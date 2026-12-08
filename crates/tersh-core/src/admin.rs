//! Remote administration: capability detection, read-only listings, parsers
//! and guarded actions. Nothing here assumes systemd, Docker or a given
//! package manager: every module reports why it is unavailable.

use crate::{Error, Result};

/// Quotes a string for a POSIX shell (single quotes).
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Caps {
    pub is_root: bool,
    pub tools: Vec<String>,
}

impl Caps {
    pub fn has(&self, t: &str) -> bool {
        self.tools.iter().any(|x| x == t)
    }
}

pub const CAPS_COMMAND: &str = "echo uid:$(id -u 2>/dev/null); for t in systemctl docker journalctl apt dnf yum pacman apk zypper crontab lsblk ip ss netstat lspci sudo ps; do command -v $t >/dev/null 2>&1 && echo has:$t; done; true";

pub fn parse_caps(out: &str) -> Caps {
    let mut c = Caps::default();
    for l in out.lines() {
        if let Some(u) = l.strip_prefix("uid:") {
            c.is_root = u.trim() == "0";
        }
        if let Some(t) = l.strip_prefix("has:") {
            c.tools.push(t.trim().to_string());
        }
    }
    c
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Module {
    Services,
    Processes,
    Logs,
    Docker,
    Users,
    Packages,
    Network,
    Storage,
    Hardware,
    Cron,
}

impl Module {
    pub const ALL: [Module; 10] = [
        Module::Services,
        Module::Processes,
        Module::Logs,
        Module::Docker,
        Module::Users,
        Module::Packages,
        Module::Network,
        Module::Storage,
        Module::Hardware,
        Module::Cron,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Module::Services => "Services",
            Module::Processes => "Processes",
            Module::Logs => "Logs",
            Module::Docker => "Docker",
            Module::Users => "Users",
            Module::Packages => "Packages",
            Module::Network => "Network",
            Module::Storage => "Storage",
            Module::Hardware => "Hardware",
            Module::Cron => "Scheduled",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

fn unavailable<T>(what: &str) -> Result<T> {
    Err(Error::Incompatible(format!(
        "{what} is not available on this server"
    )))
}

/// Command to run for a module, or the reason it cannot work here.
pub fn list_command(m: Module, caps: &Caps) -> Result<String> {
    Ok(match m {
        Module::Services => {
            if !caps.has("systemctl") { return unavailable("systemd (systemctl)"); }
            "systemctl list-units --type=service --all --no-legend --no-pager --plain 2>&1".into()
        }
        Module::Processes => {
            if !caps.has("ps") { return unavailable("ps"); }
            "ps -eo pid,user,pcpu,pmem,etime,comm 2>&1 | head -n 400".into()
        }
        Module::Logs => {
            if caps.has("journalctl") { "journalctl -n 300 --no-pager -o short 2>&1".into() }
            else { "tail -n 300 /var/log/syslog 2>/dev/null || tail -n 300 /var/log/messages 2>&1".into() }
        }
        Module::Docker => {
            if !caps.has("docker") { return unavailable("Docker"); }
            "docker ps -a --format '{{.ID}}\t{{.Names}}\t{{.Image}}\t{{.Status}}' 2>&1".into()
        }
        Module::Users => "cat /etc/passwd 2>&1".into(),
        Module::Packages => {
            if caps.has("apt") { "dpkg-query -W -f='${Package}\t${Version}\\n' 2>&1".into() }
            else if caps.has("dnf") || caps.has("yum") || caps.has("zypper") { "rpm -qa --qf '%{NAME}\t%{VERSION}-%{RELEASE}\\n' 2>&1".into() }
            else if caps.has("pacman") { "pacman -Q 2>&1 | tr ' ' '\\t'".into() }
            else if caps.has("apk") { "apk info -v 2>&1".into() }
            else { return unavailable("a supported package manager (apt, dnf, yum, zypper, pacman, apk)"); }
        }
        Module::Network => {
            if caps.has("ss") { "ss -tunap 2>&1".into() }
            else if caps.has("netstat") { "netstat -tun 2>&1".into() }
            else { return unavailable("ss/netstat"); }
        }
        Module::Storage => {
            if caps.has("lsblk") { "lsblk -P -o NAME,SIZE,TYPE,MOUNTPOINT,FSTYPE 2>&1".into() } else { "df -hP 2>&1".into() }
        }
        Module::Hardware => "uname -a; grep -m1 'model name' /proc/cpuinfo 2>/dev/null; grep MemTotal /proc/meminfo 2>/dev/null; lspci 2>/dev/null | head -n 30; true".into(),
        Module::Cron => {
            "echo '# user crontab'; crontab -l 2>&1; echo; echo '# /etc/crontab'; cat /etc/crontab 2>/dev/null; echo; echo '# systemd timers'; systemctl list-timers --no-pager 2>/dev/null; true".into()
        }
    })
}

fn split_ws(l: &str, n: usize) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut rest = l.trim_start();
    while parts.len() + 1 < n {
        match rest.find(char::is_whitespace) {
            Some(i) => {
                parts.push(rest[..i].to_string());
                rest = rest[i..].trim_start();
            }
            None => break,
        }
    }
    if !rest.is_empty() {
        parts.push(rest.trim_end().to_string());
    }
    parts
}

fn lines_table(out: &str) -> Table {
    Table {
        headers: vec!["line".into()],
        rows: out.lines().map(|l| vec![l.to_string()]).collect(),
    }
}

/// Parses command output into a table. Parsing never fails: unknown shapes
/// degrade to one raw line per row.
pub fn parse(m: Module, out: &str) -> Table {
    let h = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    match m {
        Module::Services => {
            let rows = out
                .lines()
                .filter(|l| l.contains(".service"))
                .map(|l| {
                    let l = l.trim_start_matches(['●', '*', ' ']);
                    split_ws(l, 5)
                })
                .filter(|r| r.len() >= 4)
                .collect();
            Table {
                headers: h(&["Unit", "Load", "Active", "Sub", "Description"]),
                rows,
            }
        }
        Module::Processes => {
            let mut rows: Vec<Vec<String>> = out
                .lines()
                .skip(1)
                .map(|l| split_ws(l, 6))
                .filter(|r| r.len() == 6)
                .collect();
            rows.sort_by(|a, b| {
                b[2].parse::<f64>()
                    .unwrap_or(0.0)
                    .partial_cmp(&a[2].parse::<f64>().unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            Table {
                headers: h(&["PID", "User", "CPU%", "MEM%", "Elapsed", "Command"]),
                rows,
            }
        }
        Module::Docker => Table {
            headers: h(&["ID", "Name", "Image", "Status"]),
            rows: out
                .lines()
                .map(|l| l.split('\t').map(str::to_string).collect::<Vec<_>>())
                .filter(|r| r.len() == 4)
                .collect(),
        },
        Module::Users => Table {
            headers: h(&["User", "UID", "GID", "Home", "Shell"]),
            rows: out
                .lines()
                .filter_map(|l| {
                    let f: Vec<&str> = l.split(':').collect();
                    (f.len() >= 7).then(|| {
                        vec![
                            f[0].into(),
                            f[2].into(),
                            f[3].into(),
                            f[5].into(),
                            f[6].into(),
                        ]
                    })
                })
                .collect(),
        },
        Module::Packages => Table {
            headers: h(&["Package", "Version"]),
            rows: out
                .lines()
                .filter_map(|l| {
                    let (a, b) = l.split_once('\t').or_else(|| l.split_once(' '))?;
                    Some(vec![a.to_string(), b.trim().to_string()])
                })
                .collect(),
        },
        Module::Storage if out.starts_with("NAME=") => {
            let rows = out
                .lines()
                .map(|l| {
                    let get = |k: &str| {
                        let key = format!("{k}=\"");
                        l.find(&key)
                            .map(|i| {
                                let r = &l[i + key.len()..];
                                r[..r.find('"').unwrap_or(r.len())].to_string()
                            })
                            .unwrap_or_default()
                    };
                    vec![
                        get("NAME"),
                        get("SIZE"),
                        get("TYPE"),
                        get("MOUNTPOINT"),
                        get("FSTYPE"),
                    ]
                })
                .collect();
            Table {
                headers: h(&["Name", "Size", "Type", "Mount", "FS"]),
                rows,
            }
        }
        Module::Network => {
            let mut it = out.lines();
            let header = it.next().map(|l| split_ws(l, 7)).unwrap_or_default();
            Table {
                headers: header,
                rows: it.map(|l| split_ws(l, 7)).collect(),
            }
        }
        _ => lines_table(out),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    ServiceStart(String),
    ServiceStop(String),
    ServiceRestart(String),
    ServiceEnable(String),
    ServiceDisable(String),
    Kill(u32),
    DockerStart(String),
    DockerStop(String),
    DockerRestart(String),
    DockerRemove(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planned {
    pub command: String,
    pub description: String,
    /// All actions change the remote system and require explicit confirmation.
    pub destructive: bool,
}

fn valid_name(n: &str) -> Result<&str> {
    let ok = !n.is_empty()
        && n.len() <= 128
        && n.chars()
            .all(|c| c.is_ascii_alphanumeric() || "@._:-".contains(c))
        && !n.starts_with('-');
    if ok {
        Ok(n)
    } else {
        Err(Error::Invalid(format!("unsafe name '{n}'")))
    }
}

fn privilege(caps: &Caps) -> Result<&'static str> {
    if caps.is_root {
        Ok("")
    } else if caps.has("sudo") {
        Ok("sudo -n ")
    } else {
        Err(Error::Incompatible(
            "this action needs root or passwordless sudo, neither is available".into(),
        ))
    }
}

pub fn plan(a: &Action, caps: &Caps) -> Result<Planned> {
    let (cmd, desc, destructive): (String, String, bool) = match a {
        Action::ServiceStart(n)
        | Action::ServiceStop(n)
        | Action::ServiceRestart(n)
        | Action::ServiceEnable(n)
        | Action::ServiceDisable(n) => {
            if !caps.has("systemctl") {
                return unavailable("systemd (systemctl)");
            }
            let n = valid_name(n)?;
            let verb = match a {
                Action::ServiceStart(_) => "start",
                Action::ServiceStop(_) => "stop",
                Action::ServiceRestart(_) => "restart",
                Action::ServiceEnable(_) => "enable",
                _ => "disable",
            };
            (
                format!("{}systemctl {verb} {n} 2>&1", privilege(caps)?),
                format!("systemctl {verb} {n}"),
                true,
            )
        }
        Action::Kill(pid) => {
            if *pid <= 1 {
                return Err(Error::Invalid("refusing to signal pid 0 or 1".into()));
            }
            (
                format!("kill -TERM {pid} 2>&1"),
                format!("kill -TERM {pid}"),
                true,
            )
        }
        Action::DockerStart(n)
        | Action::DockerStop(n)
        | Action::DockerRestart(n)
        | Action::DockerRemove(n) => {
            if !caps.has("docker") {
                return unavailable("Docker");
            }
            let n = valid_name(n)?;
            let verb = match a {
                Action::DockerStart(_) => "start",
                Action::DockerStop(_) => "stop",
                Action::DockerRestart(_) => "restart",
                _ => "rm",
            };
            (
                format!("docker {verb} {n} 2>&1"),
                format!("docker {verb} {n}"),
                true,
            )
        }
    };
    Ok(Planned {
        command: cmd,
        description: desc,
        destructive,
    })
}

/// Guided commands offered in the Shell tab.
pub const GUIDED: &[(&str, &str)] = &[
    ("Disk usage", "df -hP"),
    ("Memory", "free -h || cat /proc/meminfo"),
    ("Logged-in users", "who"),
    ("Last logins", "last -n 15 2>&1"),
    (
        "Top processes",
        "ps -eo pid,user,pcpu,pmem,comm 2>&1 | head -n 15",
    ),
    ("Listening ports", "ss -ltn 2>&1 || netstat -ltn 2>&1"),
    ("Kernel and OS", "uname -a; cat /etc/os-release 2>/dev/null"),
];

/// Free commands that look destructive must be confirmed by the user.
/// Single words are matched as whole tokens (so `/etc/passwd` is fine but
/// `passwd` is not); multi-word patterns are matched as phrases.
pub fn is_dangerous(cmd: &str) -> bool {
    const WORDS: &[&str] = &[
        "rm", "dd", "shutdown", "reboot", "poweroff", "halt", "passwd", "userdel", "usermod",
        "killall", "pkill", "iptables", "ufw", "sudo", "su", "fdisk", "parted", "wipefs",
        "truncate", "chattr",
    ];
    const PHRASES: &[&str] = &[
        "init 0",
        "init 6",
        ":(){",
        "> /dev/sd",
        "chmod -r",
        "chown -r",
        "systemctl stop",
        "systemctl disable",
        "systemctl mask",
        "kill -9",
        "apt remove",
        "apt purge",
        "apt-get remove",
        "dnf remove",
        "yum remove",
        "pacman -r",
        "docker rm",
        "docker system prune",
    ];
    let c = cmd.to_lowercase();
    if PHRASES.iter().any(|p| c.contains(p)) {
        return true;
    }
    c.split(|ch: char| ch.is_whitespace() || ";|&()`$<>'\"{}=".contains(ch))
        .filter(|t| !t.is_empty())
        .any(|t| WORDS.contains(&t) || t.starts_with("mkfs"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps(tools: &[&str], root: bool) -> Caps {
        Caps {
            is_root: root,
            tools: tools.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn quoting_neutralizes_shell_syntax() {
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's; rm -rf /"), "'it'\\''s; rm -rf /'");
    }

    #[test]
    fn caps_detection() {
        let c = parse_caps("uid:0\nhas:systemctl\nhas:docker\n");
        assert!(c.is_root && c.has("docker") && !c.has("apt"));
    }

    #[test]
    fn unavailable_modules_explain_themselves() {
        let c = caps(&[], false);
        assert!(list_command(Module::Services, &c).is_err());
        assert!(list_command(Module::Docker, &c).is_err());
        assert!(list_command(Module::Packages, &c).is_err());
        assert!(list_command(Module::Users, &c).is_ok());
    }

    #[test]
    fn package_manager_selection() {
        assert!(list_command(Module::Packages, &caps(&["apt"], false))
            .unwrap()
            .contains("dpkg-query"));
        assert!(list_command(Module::Packages, &caps(&["dnf"], false))
            .unwrap()
            .contains("rpm -qa"));
        assert!(list_command(Module::Packages, &caps(&["pacman"], false))
            .unwrap()
            .contains("pacman -Q"));
    }

    #[test]
    fn parses_services_processes_docker_users() {
        let t = parse(Module::Services, "ssh.service loaded active running OpenBSD Secure Shell server\n● bad.service loaded failed failed Broken thing\n");
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[0][4], "OpenBSD Secure Shell server");
        assert_eq!(t.rows[1][0], "bad.service");
        let p = parse(Module::Processes, "  PID USER %CPU %MEM ELAPSED COMMAND\n 1 root 0.0 0.1 10:00 init\n 22 bob 50.0 2.0 00:10 busy\n");
        assert_eq!(p.rows[0][0], "22", "sorted by cpu");
        let d = parse(Module::Docker, "abc\tweb\tnginx\tUp 2 hours\n");
        assert_eq!(d.rows[0], vec!["abc", "web", "nginx", "Up 2 hours"]);
        let u = parse(Module::Users, "root:x:0:0:root:/root:/bin/bash\nbad line\n");
        assert_eq!(u.rows.len(), 1);
        assert_eq!(u.rows[0][4], "/bin/bash");
    }

    #[test]
    fn parses_lsblk_pairs() {
        let t = parse(Module::Storage, "NAME=\"sda\" SIZE=\"10G\" TYPE=\"disk\" MOUNTPOINT=\"\" FSTYPE=\"\"\nNAME=\"sda1\" SIZE=\"9G\" TYPE=\"part\" MOUNTPOINT=\"/\" FSTYPE=\"ext4\"\n");
        assert_eq!(t.rows[1], vec!["sda1", "9G", "part", "/", "ext4"]);
    }

    #[test]
    fn actions_need_tools_privileges_and_safe_names() {
        let c = caps(&["systemctl", "docker"], false);
        assert!(
            plan(&Action::ServiceRestart("nginx".into()), &c).is_err(),
            "no root and no sudo"
        );
        let c = caps(&["systemctl", "sudo"], false);
        let p = plan(&Action::ServiceRestart("nginx".into()), &c).unwrap();
        assert!(p.command.starts_with("sudo -n systemctl restart nginx") && p.destructive);
        assert!(plan(
            &Action::ServiceStop("x; rm -rf /".into()),
            &caps(&["systemctl"], true)
        )
        .is_err());
        assert!(plan(
            &Action::ServiceStop("-h".into()),
            &caps(&["systemctl"], true)
        )
        .is_err());
        assert!(plan(&Action::DockerStop("web".into()), &caps(&[], true)).is_err());
        assert!(plan(&Action::Kill(1), &caps(&[], true)).is_err());
        assert!(plan(&Action::Kill(4242), &caps(&[], false)).is_ok());
    }

    #[test]
    fn dangerous_detection() {
        for c in [
            "rm -rf /tmp/x",
            "sudo ls",
            "shutdown -h now",
            "dd if=/dev/zero of=/dev/sda",
            "docker rm web",
            "systemctl stop nginx",
        ] {
            assert!(is_dangerous(c), "{c}");
        }
        for c in ["ls -la", "df -h", "cat /etc/hosts", "uname -a"] {
            assert!(!is_dangerous(c), "{c}");
        }
    }
}
