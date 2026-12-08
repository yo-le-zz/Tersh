# 🚀 Tersh v1.0.0

First release of **Tersh**, a terminal control center for your servers. 🖥️

## ✨ Highlights
- 🗂️ **Server manager** with groups, workspaces, favorites, search, history and `~/.ssh/config` import
- 🔐 **Clear authentication**: SSH agent vs key vs password explained with security levels, plus a **menu of detected key files**
- 📊 **Monitoring dashboard**: overview of every server, CPU / RAM / network charts, alerts, comparison matrix
- 📁 **SFTP explorer**: resumable transfers, copy, move, chmod, search, folder comparison, remote editing, drag & drop
- 💻 **Embedded terminal** with scrollback, mouse copy and paste
- 🛠️ **Admin screen**: services, processes, logs, Docker, users, packages, network, storage, scheduled tasks
- 🔌 **17 built-in plugins** + a documented plugin API: security audit, log inspector, Docker overview, disk hogs, updates check, SFTP tools, fleet summary and more
- 🎨 **55 themes**: dark, light, retro, high contrast and colorblind-safe
- 🛒 **Online catalogs** for themes and plugins with previews and SHA-256 checks
- 🤖 **Optional remote agent** for a persistent metrics history

## 🔒 Security
- 🛡️ Strict host key verification, never accepted silently
- 🔑 Encrypted vault (Argon2id + XChaCha20-Poly1305), optional OS keystore and TPM
- 🚨 Unofficial repositories flagged **UNVERIFIED**, plugin requests permission-checked, destructive commands from plugins refused

## 📦 Downloads
| Platform | Files |
|---|---|
| 🐧 Linux | `.tar.gz`, `.deb`, `.rpm` (amd64, arm64) + `tersh-agent-linux-<arch>` |
| 🪟 Windows | `.zip`, `.msi` (amd64, arm64) |
| 🍎 macOS | `.tar.gz`, `.dmg` (amd64, runs on Apple Silicon via Rosetta 2) |
| 🏛️ Arch | `PKGBUILD` in `packaging/arch` |

Verify downloads with `SHA256SUMS`. 🧾

## ⚠️ Honest notes
- 🧪 Many screens were written and linted but not clicked through by the author: please report bugs
- 🔧 TPM, OS keystore, `.msi`, `.dmg` and the Windows SSH agent are not validated on real hardware
- 📦 Plugins are separate processes, not an OS sandbox: install only what you trust
