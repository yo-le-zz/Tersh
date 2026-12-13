# Tersh agent and discovery

The agent is a small optional program on a server. It records detailed statistics every few seconds and keeps a persistent history. Tersh then shows per-core usage, top processes, disks, network interfaces, temperatures, GPU and container counts, and polls much more cheaply.

## Install it

  One command on the server (needs root and internet):

      curl -fsSL https://raw.githubusercontent.com/yo-le-zz/Tersh/main/scripts/install-agent.sh | sudo sh

  Add `-s -- --discoverable` after `sh` to also let Tersh find the machine on your network.

  From Tersh: Admin (F5) > Agent tab. Press d to run that one command on the server for you, D for the discoverable version, or i to upload the binary from this machine.

  Already have the binary: `sudo ./tersh-agent install` (add --discoverable).

Manage it in the same tab: s start, x stop, R restart, u uninstall, r refresh. Remove it with `sudo tersh-agent uninstall`.

## Automatic discovery

When an agent runs with --discoverable it answers a tiny UDP message (port 47474) from private addresses with its name, SSH port, system and SSH host key fingerprint. In Servers press D (or Ctrl+P > "Discover devices"):

  Enter  add the machine: the authentication wizard opens, pre-filled.
  A      add every discovered machine (SSH agent authentication).
  s      scan a given network, such as 192.168.1.0/24, when broadcast does not reach it.

When you first connect, Tersh compares the SSH fingerprint with the announced one and tells you if they match. Discovery is not authenticated: the match is a hint, you still decide.

## Safety

The agent opens no port unless --discoverable is set. It reads system files only and runs without privileges as a dynamic systemd user.
