# Status (v1.0.0)

## Implemented

SSH manager and authentication wizard, key menu, strict host keys, dashboard (overview, charts, comparison, alerts), SFTP (transfers, resume, copy, move, chmod, find, compare, edit, drag and drop), embedded terminal (scrollback, mouse copy via OSC 52, bracketed paste), admin modules (services, processes, logs, Docker, users, packages, network, storage, hardware, scheduled tasks), guided and free shell with confirmations, optional agent, encrypted vault with optional OS keystore and TPM, 55 themes, plugin runtime and API with 17 built-in plugins, online catalog with integrity checks, configurable key bindings, workspaces, command palette, connection history, automatic reconnection, notifications.

## Verification status (be honest about it)

- Tested: core logic, SSH/SFTP/shell against a real OpenSSH, plugin runtime and installer, catalog client against a local HTTP server, built-in plugin manifests and scripts, key detector, `.deb`/`.rpm` packaging. The whole workspace is type-checked and linted (`clippy -D warnings`) for Linux and for Windows.
- **Written but not exercised interactively by the author**: most TUI screens (Admin, Plugins, Settings, palette, workspaces, key menu, new dashboard charts, file editing, mouse selection) and the agent install flow. Expect small bugs; report them.
- **Not validated on real hardware**: TPM sealing, OS keystore, `.msi`, `.dmg`, PKGBUILD, system notifications on Windows/macOS, the Windows SSH agent pipe.

## Platforms

Linux (amd64, arm64), Windows (amd64, arm64) and macOS (amd64 only: it runs on Apple Silicon through Rosetta 2; there is no native arm64 macOS build).

## Known limits

- Plugins are separate processes, not OS-sandboxed.
- On Windows the SSH agent is the OpenSSH agent named pipe (Pageant is not supported).
- Remote file editing is limited to 5 MB; directory delete is non-recursive.
- The agent keeps one hour of history and requires systemd for automatic install.
