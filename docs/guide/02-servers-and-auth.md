# Servers and authentication

## Adding a server

In Servers press `a`, fill in name, host, user, port and an optional group, then choose the authentication method.

## Which authentication to choose

  SSH agent    best. Your keys stay in the ssh-agent program (or Pageant/1Password/Windows OpenSSH agent). Tersh never sees the private key and stores nothing. Run `ssh-add` first.
  Key file     good with a passphrase, weaker without. Tersh lists every private key found in ~/.ssh with its type and whether it has a passphrase. Press f to scan another folder, m to type a path.
  Password     lowest security. It is stored encrypted in the Tersh vault. Use it only when keys are impossible.

## The vault

Passwords and key passphrases live in an encrypted vault, never in the configuration files. It asks for a passphrase once per run. In Settings you can let the OS keystore or the TPM remember it. Ctrl+P > "Unlock vault" unlocks it on demand (plugins that store data, like Snippets or AI chat, need it).

## Host keys

The first time you connect, Tersh shows the server fingerprint: compare it with the real one, then press y. If a known server later shows a different key, Tersh warns loudly and needs a capital R to replace it. Never accept that without checking.

## Useful keys in Servers

  Enter connect · s disconnect · t terminal · o SFTP · m Admin · f favorite · r auto-reconnect · d delete
  w workspaces · W add or remove the selected server in the current workspace · h history · / search
  D discover Tersh agents on your network
