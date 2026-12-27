# Tersh

A terminal control center for your servers: manage SSH connections, watch live metrics, browse files over SFTP and open shells, from one keyboard-and-mouse driven TUI. Written in Rust.

## New in 1.0.2

Fleet runbooks, folder sync, tunnels and jump hosts, audit log, session recording, alert webhooks, encrypted backups, profiles and plugin author tools: see [the guide](docs/guide/11-advanced.md).

## Features

- **Servers**: groups, favorites, workspaces, search, history, `~/.ssh/config` import, automatic reconnection.
- **Authentication**: key (with passphrase), password, SSH agent, OpenSSH certificate. Strict host key verification.
- **Dashboard**: CPU, RAM, disk, network, load, uptime, temperature, GPU, processes; live graphs, comparison table, alerts. Unavailable metrics are shown as unavailable.
- **SFTP**: transfers with resume, copy, move, chmod, find, folder comparison, remote editing, drag and drop.
- **Terminal**: PTY shell, scrollback, mouse copy, paste.
- **Admin**: services, processes, logs, Docker, users, packages, network, storage, hardware, scheduled tasks, guided/free shell. Everything adapts to what the server has.
- **Optional agent** (`.deb` / `.rpm` packages that install a systemd service): detailed statistics (per core, per process, disks, network, GPU, containers), persistent history, and automatic discovery of your machines on the network ([docs/agent.md](docs/agent.md)).
- **Secrets**: encrypted vault, optional OS keystore and TPM.
- **Plugins**: 29 built-in plugins (diagnostics, security audit, Docker, logs, SFTP tools, snippets, notes, **AI chat**, **theme forge**...) plus a documented API with an encrypted per-plugin vault ([docs/bundled-plugins.md](docs/bundled-plugins.md), [docs/plugins.md](docs/plugins.md)). Online catalogs with previews, integrity checks and permissions ([docs/repositories.md](docs/repositories.md)).
- **Themes**: 55 built-in themes and a **theme maker with live preview** of the whole interface ([docs/themes.md](docs/themes.md)).
- **Built-in documentation**: Ctrl+P, type `docs` ([docs/guide](docs/guide)).
- **Customization**: Settings screen, key bindings, command palette (`Ctrl+P`).

See [docs/status.md](docs/status.md) for what has and has not been verified.

## Install in one command

| System | Command |
|---|---|
| Linux, macOS | `curl -fsSL https://raw.githubusercontent.com/yo-le-zz/Tersh/main/scripts/install.sh \| sh` |
| Windows (PowerShell) | `irm https://raw.githubusercontent.com/yo-le-zz/Tersh/main/scripts/install.ps1 \| iex` |
| Tersh agent on a Linux server | `curl -fsSL https://raw.githubusercontent.com/yo-le-zz/Tersh/main/scripts/install-agent.sh \| sudo sh` |

Each script downloads the latest release, verifies it against the published `SHA256SUMS` and installs it (add `--version vX.Y.Z` to pin a version). The agent script installs a real `.deb` or `.rpm` package (a systemd service managed by apt/dnf) when it can.

## Other ways to install

| Platform | Package |
|---|---|
| Debian / Ubuntu | `sudo dpkg -i tersh_<version>_<arch>.deb` (agent: `tersh-agent_<version>_<arch>.deb`) |
| Fedora / RPM | `sudo rpm -i tersh-<version>-1.<arch>.rpm` (agent: `tersh-agent-<version>-1.<arch>.rpm`) |
| Arch | `cd packaging/arch && makepkg -si` |
| Windows | `.msi` or `.zip` |
| macOS (Intel build, runs on Apple Silicon via Rosetta 2) | `.dmg` (drag `Tersh.app` to Applications) or `.tar.gz` |

Update: install the newer package over the old one. Uninstall: `sudo apt remove tersh`, `sudo rpm -e tersh`, `sudo pacman -R tersh`, "Apps & features" on Windows, delete the app on macOS. User data lives in the config and data directories of your platform (`TERSH_HOME` overrides them).

## Build

Requires Rust stable.

```sh
./build.sh            # Linux / macOS: checks, release build, packages in ./dist
build.bat             # Windows
cargo run -p tersh    # run from sources
```

`.deb` needs `cargo-deb`, `.rpm` needs `cargo-generate-rpm`, `.msi` needs the WiX Toolset and `cargo-wix`.

## Usage

| Key | Action |
|---|---|
| `F1`..`F8`, `Tab` | Servers, Dashboard, SFTP, Terminal, Admin, Plugins, Themes, Settings |
| `Ctrl+P` | command palette / global search |
| `a` / `i` | add a server / import `~/.ssh/config` |
| `Enter` | connect |
| `t` / `o` / `m` | open terminal / SFTP / admin on the selected connected server |
| `f`, `d`, `/`, `s` | favorite, delete, search, disconnect |
| `+` / `-` (Dashboard) | change refresh interval |
| `?` | help |

Passwords are asked once per run to unlock the vault. Themes: drop a `.toml` in the `themes` folder (see `examples/themes/nord.toml`).

## Testing

```sh
cargo test --workspace
```

Integration tests in `crates/tersh-ssh/tests/live.rs` run against a real OpenSSH server when `TERSH_TEST_SSH_PORT`, `TERSH_TEST_SSH_USER`, `TERSH_TEST_SSH_KEY` and `TERSH_TEST_SSH_PASS` are set (CI does this automatically on Linux).

## Documentation

- [Architecture](docs/architecture.md)
- [Security](docs/security.md)
- [Authentication (agent, key, password)](docs/authentication.md)
- [Built-in plugins](docs/bundled-plugins.md)
- [Plugins and API](docs/plugins.md)
- [Repositories](docs/repositories.md)
- [Remote agent](docs/agent.md)
- [Themes](docs/themes.md)
- [Status and roadmap](docs/status.md)
- [Contributing](CONTRIBUTING.md)

## Releasing

Update the version in `Cargo.toml`, add a `## vX.Y.Z` section to `CHANGELOG.md`, rewrite `RELEASE_NOTES.md` (its first line must mention the version), then push a tag `vX.Y.Z`. The release workflow checks consistency, tests, builds every platform and publishes the release using `RELEASE_NOTES.md`.

## License

MIT. Author: yolezz.
