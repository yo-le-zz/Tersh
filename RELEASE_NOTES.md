# 🚀 Tersh v1.0.2

Feedback-driven release: clearer authentication, a real key menu and a much better dashboard. 🙌

## ✨ What's new
- 🔌 **Disconnecting is obvious now**: `s` in Servers and Dashboard, a palette entry (`Ctrl+P`), hints in titles and a message when you press Enter on a connected server
- 📊 **New monitoring UI**: overview table of every server (colored bars, ⚠ alert markers) + detailed view with **CPU, RAM and network charts**, disk gauge and key metrics
- 🗝️ **Key menu**: all private keys detected in `~/.ssh` with algorithm, passphrase status, `.pub`/certificate and permission warnings. `f` scans another folder, `m` types a path
- 🛡️ **Authentication wizard** explaining **SSH agent vs key file vs password** with security levels (see `docs/authentication.md`)
- 🧾 Matching OpenSSH certificates next to a key are used automatically

## 🔐 Security
- ⚠️ Warns when a key has no passphrase or is readable by other users
- 🔒 Secrets are still stored only in the encrypted vault

## 📦 Downloads
| Platform | Files |
|---|---|
| 🐧 Linux | `.tar.gz`, `.deb`, `.rpm` (amd64, arm64) + `tersh-agent-linux-<arch>` |
| 🪟 Windows | `.zip`, `.msi` (amd64, arm64) |
| 🍎 macOS | `.tar.gz`, `.dmg` (arm64, amd64) |
| 🏛️ Arch | `PKGBUILD` in `packaging/arch` |

Verify with `SHA256SUMS`. 🧾

## ⚠️ Honest notes
- 🧪 The new wizard, key menu and dashboard compile with strict lints; the key detector has unit tests, the screens were not clicked through by the author
- 🔧 TPM, OS keystore, `.msi` and `.dmg` remain unvalidated on real hardware
