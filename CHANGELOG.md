# Changelog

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
