# Changelog

## v1.0.2

### Added
- Add-server wizard: choose the authentication method with plain explanations and security levels (SSH agent, key file, password), see `docs/authentication.md`.
- Key menu: every private key detected in `~/.ssh` (or another folder) with algorithm, passphrase status, `.pub`/certificate and permission warnings; automatic use of a matching certificate.
- Disconnect is now explained and reachable everywhere: `s` in Servers and Dashboard, palette entry, hints in titles.
- New monitoring dashboard: overview table of all servers (colored bars, alert markers), detailed view with CPU, RAM and network charts, disk gauge, key metrics.

### Changed
- Server form only asks name, host, user, port and group; authentication moved to the wizard.
- Dashboard: up/down selects the server.

## v1.0.1

### Added
- Admin screen: services, processes, logs, Docker, users, packages, network, storage, hardware, scheduled tasks. Tool and privilege detection, explicit confirmation for every action, guided and free shell with history.
- Optional remote agent (`tersh-agent`), installable and manageable from Tersh, distributed separately.
- Plugin runtime (separate processes, JSON lines, per-request permission gate), plugin API 1.0.0 with UI, metrics, SSH, SFTP and inter-plugin calls; install, update, enable, disable, uninstall, dependencies.
- Online catalog for themes and plugins with preview, UNVERIFIED warnings, SHA-256 verification, updates; theme import/export.
- Settings screen: theme, alerts, repositories, key bindings, keystore, TPM, notifications.
- Vault passphrase in the OS keystore (optional) and TPM 2.0 sealing (optional, experimental).
- SFTP: copy, move, chmod, permission display, find, folder comparison, edit with local editor, drag and drop of files, several simultaneous transfers.
- Terminal: scrollback, mouse selection copy, bracketed paste.
- Dashboard comparison table, plugin panels, agent history pre-fill.
- Command palette (Ctrl+P), workspaces, connection history, automatic reconnection with backoff, system notifications, resizable list/detail panes, configurable key bindings.

### Changed
- SFTP listings include permissions.

## v1.0.0

### Added
- TUI application: server manager, live dashboard, SFTP explorer, embedded SSH terminal, themes screen, keyboard and mouse navigation.
- SSH client built on russh: key, password, SSH agent and OpenSSH certificate authentication, strict host key verification (unknown and changed keys always require explicit confirmation).
- Monitoring over SSH (CPU, RAM, disk, network, load, uptime, temperature, GPU, processes) with live graphs, per-server refresh and threshold alerts. Unavailable metrics are shown as unavailable.
- SFTP: browse, upload, download (both resumable), mkdir, rename, delete, progress bar.
- Encrypted local vault (Argon2id + XChaCha20-Poly1305), separated from the regular configuration; secrets are wiped from memory on drop.
- Import of `~/.ssh/config`, groups, favorites, search.
- Theme format with validation and compatibility ranges; built-in dark and light themes.
- Plugin manifest, permission model and API versioning (`plugin API 1.0.0`) in `tersh-core`.
- Repository catalog model with SHA-256 integrity checks and trusted/unverified labelling.
- Packaging scripts (`build.sh`, `build.bat`), PKGBUILD, CI and tag-driven release workflows.

### Security
- Remote file names are validated before being used as local paths.
- A configuration file cannot mark a repository as official.
