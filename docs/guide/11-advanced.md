# Fleet, sync, tunnels, audit and backups

Everything here is in the command palette (`Ctrl+P`). Type the start of the name, press Enter, and answer the prompt.

## Runbooks and schedules

A runbook is a TOML file:

```toml
name = "health"
concurrency = 4          # servers at the same time
stop_on_error = true     # per server
[[steps]]
name = "disk"
run = "df -h /"
timeout = 30
```

`Fleet: run a runbook` takes the file and a target (`all`, `group:web`, `workspace:prod`, `server:db1`) among **connected** servers. A dry run is shown first; nothing runs before `y`. Results can be exported to CSV or JSON.

`Schedule: add task` repeats a runbook (`15m`, `2h`, `daily@07:30` in UTC) **while Tersh is open**. Runbooks with destructive commands never run unattended. Failures are notified and sent to the webhooks.

## Folder sync and transfers

Open SFTP in the remote folder, then `Sync: folder`: `push DIR`, `pull DIR`, `mirror-push DIR` or `mirror-pull DIR`. Files are compared by size and date. A preview is shown; a mirror deletes extra files only if every copy succeeded and the source is not empty. Copies are verified with `sha256sum` on the server. Symbolic links are ignored. Exclusions and a speed limit have their own entries. Two large transfers run at a time, the others wait.

## Tunnels and jump hosts

`Tunnel: open and save`: `8080 localhost:80` forwards your port 8080 to port 80 seen from the active server; `1080 socks` opens a SOCKS5 proxy. Ports listen on 127.0.0.1 only, without authentication: any local user can use them while open. Add `auto` to reopen the tunnel at each connection.

`Server: set jump host`: `inner=bastion` reaches `inner` through `bastion` (4 hops at most). Every host key is verified. `ProxyJump` aliases are imported from `~/.ssh/config`.

## Audit log and recordings

Connections, commands run from Tersh, transfers, tunnels, plugin actions and alerts are logged. Each line is chained to the previous one: `Audit: verify` detects edited or removed lines, but not a truncated end or a rewritten file. Commands are logged as typed: do not put passwords in them. Keys typed in the terminal are not logged.

F12 records the active terminal (everything the server prints) into an asciicast v2 file. Recordings can be listed, searched and replayed, and are readable by `asciinema`.

## Alerts

`Alerts: add rule`: `cpu 90 60 web critical` raises a critical alert when CPU stays above 90 % for 60 s on the group `web` (without `critical` it is a warning). The history is in the audit log. Each problem is reported once, then when it resolves. You can acknowledge, silence a server, and send to Slack, Discord or ntfy. The webhook address is a secret stored in `config.toml`.

## Backups and profiles

`Backup: create` writes servers, settings, known hosts, themes and the vault into one file encrypted with your passphrase. Plugin files are saved too, but restored only when you name `plugins`, and disabled until you enable them again. `Backup: restore` takes `file servers,themes overwrite`; existing files are kept unless `overwrite` is given. Restart Tersh after a restore.

`tersh --profile work` uses separate servers, settings, vault and plugins.

## Plugin authors

`tersh plugin new my-plugin [sh|python|rust]`, then `validate`, `test` (requests are simulated) and `pack`, which prints the catalog entry (add the download `url`). A Rust skeleton is built with `cargo build --release`, then the binary is copied to `plugin.bin`. `keygen` and `sign` produce the `publisher` and `signature` fields of a catalog entry; once installed signed, updates must keep the same key.
