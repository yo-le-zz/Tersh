# Changelog

## v1.0.1

### Added
- **29 built-in plugins** (12 new): AI chat (OpenAI-compatible, Ollama, LM Studio, OpenRouter, Anthropic), theme forge, snippets, server notes, fleet exec, net probe, web check, SSH config export, user audit, SSH keys audit, time sync, memory doctor. Plugins that only add commands start on first use.
- **Plugin API**: blocking dialogs (`ask_user`, `show_text`), encrypted per-plugin vault with a derived key per plugin, HTTP requests, theme read/preview/save, settings, server add/update/remove, connect/disconnect, SFTP read/write, navigation, active server. New permissions: servers_write, connections, config, themes, vault, network. Manifests can carry a `usage` text.
- **Theme maker** with live preview of the whole interface and WCAG contrast ratios.
- **Tersh agent v2**: per core, per process, disks, network interfaces, temperatures, GPU and container statistics; `.deb` and `.rpm` packages that install a systemd service; `tersh-agent install/uninstall`; Tersh polls it with one cheap call.
- **Automatic discovery** of machines running the agent on the LAN (broadcast or subnet scan) and one-step server creation with fingerprint comparison.
- **One-command installers**: `scripts/install.sh`, `scripts/install.ps1`, `scripts/install-agent.sh`, all verifying SHA-256.
- **Built-in documentation** (Ctrl+P, `docs`) with a guide for every feature, and per-plugin usage instructions (key `u` in Plugins).
- Command palette entries to unlock the vault, discover devices, open the theme maker and read the docs.

### Changed
- Performance: the interface redraws only when something changed, built-in plugins start on demand, the plugin list is cached, the probe command is lighter, release builds use full LTO.
- Linux binaries are built on Ubuntu 22.04 (glibc 2.35) for wider compatibility.
- The command guard now matches whole words (`/etc/passwd` is fine, `passwd` is not).

### Fixed
- Windows installer (`.msi`): `cargo wix` is now called with the package name.
- The keystore option is only enabled when the OS keystore really returns what it stored.

## v1.0.0

First release.

### Features
- Server manager: groups, favorites, workspaces, search, history, `~/.ssh/config` import, automatic reconnection.
- SSH client on russh: key (with passphrase), password, SSH agent and OpenSSH certificate authentication; strict host key verification. Add-server wizard that explains each method and its security level, and a menu of the private keys detected in `~/.ssh`.
- Dashboard: overview of all servers, CPU/RAM/network charts, disk gauge, comparison matrix, threshold alerts; unavailable metrics shown as such. Optional remote agent for a persistent history.
- SFTP explorer: transfers with resume, copy, move, chmod, find, folder comparison, remote editing, drag and drop, parallel transfers.
- Embedded terminal: PTY shell, scrollback, mouse copy, paste.
- Admin screen: services, processes, logs, Docker, users, packages, network, storage, hardware, scheduled tasks, guided and free shell with confirmations.
- Encrypted vault (Argon2id + XChaCha20-Poly1305) with optional OS keystore and TPM 2.0 (experimental).
- 55 built-in themes, theme import/export, online catalog.
- Plugin runtime and API 1.0.0 (separate processes, per-request permission gate) with 17 built-in plugins; online catalog with previews, UNVERIFIED warnings and SHA-256 verification.
- Settings screen, configurable key bindings, command palette (Ctrl+P), notifications.
- Packaging: `build.sh` and `build.bat`, `.deb`, `.rpm`, `.msi`, `.dmg`, PKGBUILD, CI and tag-driven release workflows.

### Platforms
Linux amd64/arm64, Windows amd64/arm64, macOS amd64 (Rosetta 2 on Apple Silicon).

### Security
- Remote file names, archives and plugin entry points are validated against path traversal.
- A configuration file cannot mark a repository as official.
- Destructive or privileged commands from plugins are refused.
