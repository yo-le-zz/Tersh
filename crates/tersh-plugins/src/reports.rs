//! Plugins made of read-only diagnostic scripts. Every script avoids
//! destructive or privileged commands: Tersh would refuse them anyway.

use crate::common::{run_commands, Cmd};

const LOGS: &[Cmd] = &[
    Cmd {
        name: "errors",
        title: "Recent errors",
        script: r#"if command -v journalctl >/dev/null 2>&1; then journalctl -p err -n 80 --no-pager 2>&1; else tail -n 80 /var/log/syslog 2>/dev/null || tail -n 80 /var/log/messages 2>&1; fi"#,
    },
    Cmd {
        name: "auth",
        title: "Authentication failures",
        script: r#"if command -v journalctl >/dev/null 2>&1; then journalctl -n 500 --no-pager 2>/dev/null | grep -iE 'failed password|authentication failure|invalid user' | tail -n 60; else grep -iE 'failed password|authentication failure|invalid user' /var/log/auth.log /var/log/secure 2>/dev/null | tail -n 60; fi; echo; echo '(empty output means nothing found or no read access)'"#,
    },
    Cmd {
        name: "kernel",
        title: "Kernel messages",
        script: "dmesg 2>&1 | tail -n 80",
    },
    Cmd {
        name: "boot",
        title: "Boot warnings",
        script: "journalctl -b -p warning -n 80 --no-pager 2>&1",
    },
];

const SERVICES: &[Cmd] = &[
    Cmd { name: "failed", title: "Failed services", script: "systemctl --failed --no-pager 2>&1" },
    Cmd { name: "running", title: "Running services", script: "systemctl list-units --type=service --state=running --no-pager --no-legend 2>&1 | head -n 80" },
    Cmd { name: "timers", title: "Timers", script: "systemctl list-timers --all --no-pager 2>&1 | head -n 40" },
    Cmd { name: "blame", title: "Slowest services at boot", script: "systemd-analyze blame 2>&1 | head -n 25" },
];

const PROCESSES: &[Cmd] = &[
    Cmd { name: "cpu", title: "Top CPU processes", script: "ps -eo pid,user,pcpu,pmem,etime,comm --sort=-pcpu 2>&1 | head -n 20" },
    Cmd { name: "mem", title: "Top memory processes", script: "ps -eo pid,user,pcpu,pmem,rss,comm --sort=-pmem 2>&1 | head -n 20" },
    Cmd { name: "zombies", title: "Zombie processes", script: r#"ps -eo pid,ppid,stat,comm 2>&1 | awk 'NR==1 || $3 ~ /^Z/'; echo; echo "count: $(ps -eo stat 2>/dev/null | grep -c '^Z')""# },
    Cmd { name: "load", title: "Load and limits", script: "uptime; echo; echo \"cpus: $(nproc 2>/dev/null)\"; echo; echo 'open files (used, free, max):'; cat /proc/sys/fs/file-nr 2>&1" },
];

const DOCKER: &[Cmd] = &[
    Cmd {
        name: "ps",
        title: "Docker containers",
        script: r#"docker ps -a --format 'table {{.Names}}\t{{.Image}}\t{{.Status}}\t{{.Ports}}' 2>&1"#,
    },
    Cmd {
        name: "stats",
        title: "Docker resource usage",
        script: r#"docker stats --no-stream --format 'table {{.Name}}\t{{.CPUPerc}}\t{{.MemUsage}}\t{{.NetIO}}' 2>&1"#,
    },
    Cmd {
        name: "df",
        title: "Docker disk usage",
        script: "docker system df 2>&1",
    },
    Cmd {
        name: "images",
        title: "Docker images",
        script: r#"docker images --format 'table {{.Repository}}\t{{.Tag}}\t{{.Size}}\t{{.CreatedSince}}' 2>&1"#,
    },
];

const DISK: &[Cmd] = &[
    Cmd { name: "dirs", title: "Largest directories", script: r#"for d in /var /home /tmp /opt; do echo "== $d"; timeout 20 du -xh --max-depth=1 $d 2>/dev/null | sort -rh | head -n 8; done"# },
    Cmd { name: "files", title: "Files larger than 200 MB", script: "timeout 25 find / -xdev -type f -size +200M 2>/dev/null | head -n 20 | xargs -r ls -lh 2>/dev/null; echo '(search limited to 25 s)'" },
    Cmd { name: "mounts", title: "Filesystems", script: "df -hT 2>&1" },
    Cmd { name: "inodes", title: "Inode usage", script: "df -i 2>&1" },
];

const NET: &[Cmd] = &[
    Cmd {
        name: "check",
        title: "Connectivity check",
        script: r#"echo '== default route'; ip route 2>&1 | head -n 5; echo; echo '== ping 1.1.1.1'; ping -c 3 -W 2 1.1.1.1 2>&1 | tail -n 4; echo; echo '== DNS lookup'; getent hosts example.org 2>&1 || echo 'DNS lookup failed'"#,
    },
    Cmd {
        name: "listen",
        title: "Listening ports",
        script: "ss -ltnup 2>&1 || netstat -ltnup 2>&1",
    },
    Cmd {
        name: "addr",
        title: "Network interfaces",
        script: "ip -br addr 2>&1 || ip addr 2>&1",
    },
    Cmd {
        name: "summary",
        title: "Connection summary",
        script: "ss -s 2>&1",
    },
];

const UPDATES: &[Cmd] = &[
    Cmd {
        name: "pending",
        title: "Pending updates",
        script: r#"if command -v apt >/dev/null 2>&1; then apt list --upgradable 2>/dev/null | tail -n +2 | head -n 60; elif command -v dnf >/dev/null 2>&1; then dnf -q check-update 2>&1 | head -n 60; elif command -v pacman >/dev/null 2>&1; then (checkupdates 2>&1 || pacman -Qu 2>&1) | head -n 60; elif command -v apk >/dev/null 2>&1; then apk version -l '<' 2>&1 | head -n 60; else echo 'no supported package manager found'; fi; echo; if [ -f /var/run/reboot-required ]; then echo 'A restart is needed to finish updates'; else echo 'no restart flag set'; fi"#,
    },
    Cmd {
        name: "os",
        title: "OS and kernel",
        script: "cat /etc/os-release 2>&1; echo; uname -r; uptime -p 2>&1",
    },
];

const CERTS: &[Cmd] = &[
    Cmd {
        name: "letsencrypt",
        title: "Let's Encrypt certificates",
        script: r#"if [ -d /etc/letsencrypt/live ]; then for d in $(ls /etc/letsencrypt/live 2>/dev/null); do f=/etc/letsencrypt/live/$d/cert.pem; if [ -r "$f" ]; then printf '%s: ' "$d"; openssl x509 -enddate -noout -in "$f" 2>&1; else echo "$d: not readable (needs higher privileges)"; fi; done; else echo 'no /etc/letsencrypt/live directory'; fi"#,
    },
    Cmd {
        name: "hostkeys",
        title: "SSH host key fingerprints",
        script: r#"for f in /etc/ssh/ssh_host_*_key.pub; do ssh-keygen -lf "$f" 2>&1; done"#,
    },
];

const HARDWARE: &[Cmd] = &[
    Cmd { name: "cpumem", title: "CPU and memory", script: "grep -m1 'model name' /proc/cpuinfo; echo \"cpus: $(nproc 2>/dev/null)\"; grep -E 'MemTotal|SwapTotal' /proc/meminfo" },
    Cmd { name: "disks", title: "Disks", script: "lsblk -o NAME,SIZE,TYPE,MODEL,MOUNTPOINT 2>&1 || df -h" },
    Cmd { name: "pci", title: "PCI and USB devices", script: "(lspci 2>&1 | head -n 30); echo; (lsusb 2>&1 | head -n 20)" },
    Cmd { name: "temps", title: "Temperatures", script: r#"if command -v sensors >/dev/null 2>&1; then sensors 2>&1; else for z in /sys/class/thermal/thermal_zone*; do [ -r "$z/temp" ] && echo "$(cat $z/type): $(( $(cat $z/temp) / 1000 )) C"; done; fi"# },
];

pub fn log_inspector() -> Result<(), String> {
    run_commands("log-inspector", LOGS)
}
pub fn service_doctor() -> Result<(), String> {
    run_commands("service-doctor", SERVICES)
}
pub fn process_doctor() -> Result<(), String> {
    run_commands("process-doctor", PROCESSES)
}
pub fn docker_overview() -> Result<(), String> {
    run_commands("docker-overview", DOCKER)
}
pub fn disk_hogs() -> Result<(), String> {
    run_commands("disk-hogs", DISK)
}
pub fn net_diagnostics() -> Result<(), String> {
    run_commands("net-diagnostics", NET)
}
pub fn updates_check() -> Result<(), String> {
    run_commands("updates-check", UPDATES)
}
pub fn cert_watch() -> Result<(), String> {
    run_commands("cert-watch", CERTS)
}
pub fn hardware_report() -> Result<(), String> {
    run_commands("hardware-report", HARDWARE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Our own scripts must never trip the guard that refuses destructive commands.
    #[test]
    fn scripts_are_not_flagged_dangerous() {
        for set in [
            LOGS, SERVICES, PROCESSES, DOCKER, DISK, NET, UPDATES, CERTS, HARDWARE,
        ] {
            for c in set {
                assert!(
                    !tersh_core::admin::is_dangerous(c.script),
                    "{} is flagged dangerous",
                    c.name
                );
            }
        }
    }
}
