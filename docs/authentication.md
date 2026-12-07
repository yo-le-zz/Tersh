# Authentication: SSH agent, private key, password

| Method | Security | What it means |
|---|---|---|
| **SSH agent** | High | Your keys live in a separate program (`ssh-agent`, Pageant, 1Password, Windows OpenSSH agent). Tersh asks it to sign the login challenge and never sees the private key. Tersh stores nothing. You need an agent running with a key loaded (`ssh-add`). |
| **Private key file** | High with a passphrase, medium without | Tersh reads the key file when connecting. With a passphrase, a stolen file is useless; without one, anyone who obtains the file can log in. A passphrase you enter is stored encrypted in the Tersh vault. If a `<key>-cert.pub` OpenSSH certificate sits next to the key, it is used automatically. |
| **Password** | Lowest | Passwords can be guessed, phished, reused or leaked, and Tersh must keep it (encrypted in the vault). Use it only when the server refuses keys. |

Recommendation: a key with a passphrase loaded in an SSH agent is the best combination. Then disable password login on the server.

## The key menu

Choosing "Private key file" opens a menu of every private key detected in `~/.ssh`, with its algorithm, whether it is protected by a passphrase, companion `.pub` and certificate files, and a warning when the file is readable by other users. `f` scans another folder, `m` lets you type a path. Keys that are not private keys (public keys, `known_hosts`, `config`) are never listed.

## Not to be confused

"SSH agent" (`ssh-agent`) is about authentication. The optional **Tersh agent** (Admin > Tersh agent) is a small program on the server that records metrics history. They are unrelated.

## Disconnecting

Servers screen: `s` on the selected server. Dashboard: `s` disconnects the server you are looking at. Command palette (`Ctrl+P`): "Disconnect: <server>".
