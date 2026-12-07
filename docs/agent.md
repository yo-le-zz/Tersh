# Remote agent (optional)

`tersh-agent` samples the same metrics as the dashboard every 5 s on the server and keeps one hour of history in `/var/lib/tersh-agent/history.jsonl`. When an agent answers at connection time, Tersh pre-fills its graphs with that history. Tersh talks to it by running `tersh-agent query` over the existing SSH session: no port is opened and no extra authentication exists.

The agent is never required. Without it, every feature works over plain SSH.

## Install from Tersh

Admin screen (F5), `Agent` tab, press `i`. Needs systemd and root or passwordless sudo. Tersh detects the server architecture, uploads `tersh-agent-linux-<arch>` (from the folder set in Settings, or next to the `tersh` binary), installs the hardened systemd unit and starts it. Start, stop, restart, status and uninstall are in the same tab.

## Install manually

```sh
sudo install -m 755 tersh-agent-linux-amd64 /usr/local/bin/tersh-agent
sudo tee /etc/systemd/system/tersh-agent.service <<'EOF'
[Unit]
Description=Tersh agent (metrics history)
After=network.target
[Service]
ExecStart=/usr/local/bin/tersh-agent run
Restart=on-failure
DynamicUser=yes
StateDirectory=tersh-agent
ProtectSystem=strict
ProtectHome=yes
NoNewPrivileges=yes
[Install]
WantedBy=multi-user.target
EOF
sudo systemctl daemon-reload && sudo systemctl enable --now tersh-agent
```

Update: install the new binary over the old one and restart. Uninstall: `u` in the Agent tab, or `systemctl disable --now tersh-agent` and remove the unit and binary.

The agent binaries (`tersh-agent-linux-amd64`, `tersh-agent-linux-arm64`) are published separately from the client in each release.
