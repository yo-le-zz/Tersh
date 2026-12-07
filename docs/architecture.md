# Architecture

```
crates/
  tersh-core   configuration, model, vault, known hosts, themes, metrics parsing,
               alerts, plugin manifests/permissions, repository catalog. No network, no UI.
  tersh-ssh    russh-based transport: connect/auth/host key check, exec, shell, SFTP.
  tersh-tui    the `tersh` binary: ratatui UI, vt100 terminal emulation, event loop.
```

## Decisions

- **Rust + tokio + russh**: pure-Rust SSH, no OpenSSL dependency to ship on Windows/macOS, works with any standard SSH server.
- **ratatui + crossterm**: mature cross-platform TUI with mouse support.
- **vt100** for the embedded terminal: parses the remote byte stream into a screen model that the UI renders.
- **Core without I/O dependencies on the network**: everything security-relevant (vault, host keys, manifests, integrity) is unit-tested without a server.
- **Event loop**: the UI thread owns all state. Async tasks (connect, metrics polling, SFTP, shells) only send `Ev` messages over a channel, so there is no shared mutable state to lock.
- **Metrics without an agent**: one read-only shell probe (`/proc`, `df`, optional `nvidia-smi`) per refresh. Every field is optional. See `docs/status.md` for the agent decision.
- **Host keys**: the connection handler refuses unknown/changed keys and reports them through typed errors; the UI asks the user and retries. Nothing is accepted silently.
