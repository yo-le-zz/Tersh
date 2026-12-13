# Admin, Docker and services

Open Admin with `m` on a connected server, or press F5.

## Moving around

  PageUp / PageDown  switch tab (Services, Processes, Logs, Docker, Users, Packages, Network, Storage, Hardware, Scheduled, Shell, Agent)
  Up / Down choose a row · / filter · r refresh

## Using Docker, step by step

  1. Connect to the server, press m, then PageDown until the Docker tab.
  2. You see every container with its image and status.
  3. Select a container, then press s (start), x (stop), R (restart) or D (remove). Tersh shows the exact command and asks you to confirm with y.
  4. Result and errors appear in the Output panel under the table.

If the tab says "unavailable", Docker is not installed on that server. If you get "permission denied", the account you connect with is not root and not in the docker group. For a read-only overview with stats and disk usage, enable the "Docker overview" plugin and use Ctrl+P > "Docker".

## Services (systemd)

Same keys: s start, x stop, R restart, e enable at boot, D disable. Needs root or passwordless sudo on the server; Tersh tells you when it is missing.

## The Shell tab

Type a command and press Enter. Commands that look destructive ask for confirmation. Up/Down browse your history. Ctrl+G cycles ready-made commands, Ctrl+T cycles tools added by plugins.

## Everything adapts to the server

A missing tool (no systemd, no Docker, another package manager) is reported plainly instead of failing.
