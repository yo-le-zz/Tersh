# 🚀 Tersh v1.0.2

Fleet operations, sync, tunnels, and a serious security pass. 🔒

## ✨ What's new
- 📁 **Folder transfers** and **folder sync** with preview, mirror mode and SHA-256 checks
- 🛰️ **Runbooks** on many servers, **scheduled tasks**, CSV/JSON export
- 🚇 **Tunnels** (local and SOCKS5) and **jump hosts**
- 🧾 **Audit log**, 🎬 **session recording and replay** (F12)
- 🔔 **Alerts** with delays, silence and webhooks
- 💾 **Encrypted backups** and **profiles**
- 🧩 **Plugin API 1.1**, author tools and signed catalog entries

Every new tool is in the command palette (`Ctrl+P`). Guide: `Ctrl+P` then `docs`.

## 🔒 Security
Escape sequence filtering, checked redirects, safer plugin archives, confirmed plugin writes, updated dependencies, attested builds.

## ⚠️ Upgrade notes
- Your vault is upgraded to a new format at its next save; v1.0.1 cannot read it afterwards. Back up `vault.bin` first if you may downgrade.
- Third-party plugins without a `usage` text can no longer be installed.

## 📦 Install
| System | Command |
|---|---|
| 🐧🍎 Linux, macOS | `curl -fsSL https://raw.githubusercontent.com/yo-le-zz/Tersh/main/scripts/install.sh \| sh` |
| 🪟 Windows | `irm https://raw.githubusercontent.com/yo-le-zz/Tersh/main/scripts/install.ps1 \| iex` |
| 🤖 Agent (server) | `curl -fsSL https://raw.githubusercontent.com/yo-le-zz/Tersh/main/scripts/install-agent.sh \| sudo sh` |

## 📦 Downloads
| Platform | Files |
|---|---|
| 🐧 Linux | `.tar.gz`, `.deb`, `.rpm` (amd64, arm64), agent: `tersh-agent_*.deb`, `tersh-agent-*.rpm`, `tersh-agent-linux-<arch>` |
| 🪟 Windows | `.zip`, `.msi` (amd64, arm64) |
| 🍎 macOS | `.tar.gz`, `.dmg` (amd64, runs on Apple Silicon via Rosetta 2) |
| 🏛️ Arch | `PKGBUILD` in `packaging/arch` |

Verify downloads with `SHA256SUMS`. 🧾

## 🔒 Security
- 🛡️ Plugin vault encrypted with a per-plugin derived key, discovery is opt-in and private-network only
- 🧪 Installers refuse anything that does not match the published checksums

## ⚠️ Honest notes
- 🧪 Many new screens and flows were written and linted but not clicked through by the author: please report bugs
- 🔧 AI providers, discovery over real networks and the agent packages on a real systemd machine are untested end to end
- 📦 Plugins are separate processes, not an OS sandbox
