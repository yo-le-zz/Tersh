# 🚀 Tersh v1.0.1

A big step forward: more plugins, AI, a live theme maker, a much stronger agent and one-command installs. 🎉

## ✨ What's new
- 🔌 **29 built-in plugins** (12 new) with step-by-step usage text: press `u` in the Plugins screen
- 🤖 **AI chat**: OpenAI-compatible, Ollama, LM Studio, OpenRouter, Anthropic. Ask it about the active server. It only suggests, never executes
- 🎨 **Theme maker** with live preview of the whole interface + contrast checker, and the **Theme forge** plugin (palette from one color)
- 🧩 **Much richer plugin API**: dialogs, HTTP, servers, themes, settings, SFTP read/write, and an **encrypted vault per plugin** (key derived per plugin)
- 📡 **Tersh agent v2**: per-core, per-process, disks, network, GPU, containers; `.deb` and `.rpm` packages that install the systemd service by themselves
- 🔎 **Automatic discovery** of your machines running the agent, then one-step pairing with SSH (with fingerprint check)
- ⚡ **One command to install**: Tersh (Linux, macOS, Windows) and the agent, with SHA-256 verification
- 📚 **Built-in documentation**: `Ctrl+P` then `docs`
- 🚀 **Performance**: redraw only on change, plugins start on demand, lighter probes, full LTO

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
