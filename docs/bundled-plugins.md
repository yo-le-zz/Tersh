# Built-in plugins

Tersh ships with 17 plugins. They run inside the Tersh executable (`tersh --plugin <id>`) as separate processes speaking the normal plugin protocol, with the same permission checks as third-party plugins. They are installed disabled: in the Plugins screen (F6) press **A** to enable all of them at once (you confirm the permissions), or Enter on one to choose permissions individually.

Commands appear in the command palette (**Ctrl+P**) as `Plugin <id>: <title>`. Plugins that look at a server use the **active** (last selected, connected) server. Every command they run on a server is read-only; Tersh refuses destructive or privileged commands from plugins.

| Plugin | What it adds | Permissions |
|---|---|---|
| fleet-summary | Dashboard panel (connected count, average CPU/RAM, busiest server) and an overview view with a CPU graph | ui, servers_read, metrics |
| metrics-export | Exports the current metrics of every connected server to a CSV file in your home folder | ui, servers_read, metrics |
| session-journal | Records connections, disconnections and alerts; "Show the session journal" | ui, events |
| theme-rotator | Next, previous and random theme | ui |
| theme-by-time | Automatic day/night theme (off until you toggle it) | ui |
| admin-toolkit | 22 ready-made read-only commands for the Admin shell (Ctrl+T) | ui |
| security-audit | Audit of the active server: SSH settings, UID 0 accounts, open ports, restart flag, with a findings summary | ui, ssh_exec |
| log-inspector | Recent errors, authentication failures, kernel and boot messages | ui, ssh_exec |
| service-doctor | Failed and running services, timers, slowest services at boot | ui, ssh_exec |
| process-doctor | Top CPU and memory processes, zombies, load and limits | ui, ssh_exec |
| docker-overview | Containers, resource usage, disk usage, images | ui, ssh_exec |
| disk-hogs | Largest directories and files, filesystems, inodes | ui, ssh_exec |
| net-diagnostics | Connectivity check, listening ports, interfaces, connection summary | ui, ssh_exec |
| updates-check | Pending updates (apt, dnf, pacman, apk) and restart flag | ui, ssh_exec |
| cert-watch | Let's Encrypt certificate expiry, SSH host key fingerprints | ui, ssh_exec |
| hardware-report | CPU, memory, disks, PCI/USB devices, temperatures | ui, ssh_exec |
| sftp-tools | In the SFTP explorer (key `a`): checksum, stat, preview, tail, word count, file type, size | ui, ssh_exec |

Tools that need privileges (for example reading `/etc/letsencrypt`) report "not readable" instead of escalating. Reports adapt to what the server has: a missing tool (Docker, systemd, a package manager) shows its own error message.

Writing your own: see [plugins.md](plugins.md). The built-in plugins are small Rust modules in `crates/tersh-plugins` and are good examples.
