# Built-in plugins

Tersh ships with 29 plugins. They run inside the Tersh executable (`tersh --plugin <id>`) as separate processes speaking the normal plugin protocol, with the same permission checks as third-party plugins. They are installed disabled.

## How to use them (step by step)

1. Press **F6** (Plugins). Press **A** to enable all built-in plugins (you confirm the permissions), or **Enter** on one to choose its permissions.
2. Press **u** on a plugin for plain-language instructions.
3. Press **Ctrl+P** and type a word of what you want ("docker", "security", "theme"...). Entries are named `Plugin <id>: <command>`.
4. Connect to a server first for plugins that look at a server (Servers screen, Enter). They use the **active** server, the last one you selected.
5. Results open in a window; press any key to close it.

Plugins that only add commands are started the first time you use them, so an idle Tersh runs almost no extra process. Every command they run on a server is read-only; Tersh refuses destructive or privileged commands from plugins.

Plugins that store data (snippets, server-notes, ai-chat) use their own encrypted vault: unlock the main vault first with Ctrl+P, "Unlock vault".

| Plugin | What it does | Permissions |
|---|---|---|
| fleet-summary | Dashboard panel and view: connected servers, average CPU/RAM, busiest server | ui, servers_read, metrics |
| session-journal | Connections, disconnections and alerts of the session | ui, events |
| theme-by-time | Automatic day/night theme (off until toggled) | ui |
| metrics-export | Current metrics of every connected server to a CSV file | ui, servers_read, metrics |
| theme-rotator | Next, previous and random theme | ui |
| theme-forge | Full theme from one accent color, live preview of the whole UI, saved on request | ui, themes |
| admin-toolkit | 22 ready-made read-only commands for the Admin shell (Ctrl+T) | ui |
| security-audit | SSH settings, UID 0 accounts, open ports, restart flag, with a findings summary | ui, ssh_exec |
| log-inspector | Recent errors, authentication failures, kernel and boot messages | ui, ssh_exec |
| service-doctor | Failed and running services, timers, slowest services at boot | ui, ssh_exec |
| process-doctor | Top CPU and memory processes, zombies, load and limits | ui, ssh_exec |
| memory-doctor | Memory and swap, largest processes, out-of-memory events | ui, ssh_exec |
| docker-overview | Containers, resource usage, disk usage, images | ui, ssh_exec |
| disk-hogs | Largest directories and files, filesystems, inodes | ui, ssh_exec |
| net-diagnostics | Connectivity check, listening ports, interfaces, connection summary | ui, ssh_exec |
| updates-check | Pending updates (apt, dnf, pacman, apk) and restart flag | ui, ssh_exec |
| cert-watch | Let's Encrypt certificate expiry, SSH host key fingerprints | ui, ssh_exec |
| hardware-report | CPU, memory, disks, PCI/USB devices, temperatures | ui, ssh_exec |
| user-audit | Accounts that can log in, administrator groups, last logins, sessions | ui, ssh_exec |
| keys-audit | Fingerprints of authorized SSH keys on the server | ui, ssh_exec |
| time-sync | Time synchronization status (timedatectl, chrony, ntp) | ui, ssh_exec |
| sftp-tools | In the SFTP explorer (key a): checksum, stat, preview, tail, word count, type, size | ui, ssh_exec |
| snippets | Save commands under a name and run them on the active server (stored encrypted) | ui, ssh_exec, vault |
| server-notes | Per-server notes (stored encrypted) | ui, vault |
| fleet-exec | One read-only command on all connected servers at once | ui, servers_read, ssh_exec |
| net-probe | TCP port check from your machine, with latency | ui |
| web-check | Status, time and size of a web address | ui, network |
| ssh-export | Your servers as an OpenSSH config file in your home folder | ui, servers_read |
| ai-chat | Chat with an AI and ask it about the active server (OpenAI-compatible, Ollama, Anthropic) | ui, ssh_exec, metrics, vault, network |

## Example: Docker

1. Enable "Docker overview" (F6, Enter, or A).
2. Connect to a server that has Docker.
3. Ctrl+P, type `docker`, pick "Plugin docker-overview: Docker containers". Other entries show resource usage, disk usage and images.
4. To start, stop, restart or remove a container use Admin (F5) > Docker tab instead (with confirmation).

If Docker is missing, or your account may not run `docker`, the window shows Docker's own error.

## Example: AI chat

See the guide "AI chat" (Ctrl+P, type `docs`). In short: unlock the vault, run "AI chat: Set up the AI provider", then "Chat with the AI" or "Ask the AI about the active server".

Writing your own: [plugins.md](plugins.md). The built-in plugins are small Rust modules in `crates/tersh-plugins`.
