# Status (v1.0.2)

## Implemented

SSH manager and auth, strict host keys, dashboard with comparison and alerts, SFTP (transfers, resume, copy, move, chmod, find, compare, edit, drag and drop of files), embedded terminal (scrollback, mouse copy via OSC 52, bracketed paste), admin modules (services, processes, logs, Docker, users, packages, network, storage, hardware, scheduled tasks), guided and free shell with confirmations, optional agent, encrypted vault with optional OS keystore and TPM, themes, plugin runtime and API, online catalog with integrity checks, configurable key bindings, workspaces, command palette (global search), connection history, automatic reconnection, notifications.

## Verification status (be honest about it)

- Unit/integration tested: core logic, SSH/SFTP/shell against a real OpenSSH, plugin runtime and installer, catalog client against a local HTTP server, packaging of `.deb`/`.rpm`.
- **Written but not exercised interactively by the author (v1.0.1 and v1.0.2)**: the add-server wizard, key menu, new dashboard charts, the new TUI screens (Admin, Plugins, Settings, palette, workspaces, comparison table, file editing, mouse selection) and the agent install flow. They compile with clippy `-D warnings` and their pure logic has unit tests. Expect small bugs; report them.
- **Not validated on real hardware**: TPM sealing (follows tpm2-tools docs), OS keystore (no keystore in the build environment), `.msi`, `.dmg`, PKGBUILD, system notifications on Windows/macOS.

## Known limits

- Plugins are separate processes, not OS-sandboxed.
- Remote file editing is limited to 5 MB; directory delete is non-recursive.
- Resizable panels: the Servers screen list/detail split (keys `<` `>` or mouse drag).
- The agent keeps one hour of history and requires systemd for automatic install.
