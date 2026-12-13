# Tersh agent

An optional program for Linux servers. It records detailed statistics every few seconds and keeps a persistent history (one hour). With it, Tersh shows per-core usage, the top processes, disks, network interfaces, temperatures, GPU and container counts (press `x` on the Dashboard), pre-fills the graphs with past data, and polls the server much more cheaply. Without it everything still works over plain SSH.

Tersh reaches the agent through the existing SSH connection (`tersh-agent query`): **no port is opened**, except UDP 47474 when you enable discovery.

## Install it in one command

On the server, as root:

    curl -fsSL https://raw.githubusercontent.com/yo-le-zz/Tersh/main/scripts/install-agent.sh | sudo sh

Add `-s -- --discoverable` after `sh` to let Tersh find the machine on your network. On systems with systemd the script installs a real package (`.deb` with dpkg, `.rpm` with rpm), so the agent is a normal system service: enabled at boot, started now, removable with `apt remove tersh-agent` or `dnf remove tersh-agent`. Without a package manager it installs the plain binary.

From Tersh: Admin (F5) > Agent tab. `d` runs that same command on the server for you, `D` does it with discovery enabled, `i` uploads the binary from your machine. `s`, `x`, `R`, `u`, `r` start, stop, restart, uninstall and refresh.

## Install from the packages

Each release contains `tersh-agent_<version>_<arch>.deb` and `tersh-agent-<version>-1.<arch>.rpm` (amd64, arm64):

    sudo dpkg -i tersh-agent_1.0.1_amd64.deb          # Debian, Ubuntu
    sudo rpm -i tersh-agent-1.0.1-1.x86_64.rpm        # Fedora, RHEL, openSUSE

The package installs `/usr/bin/tersh-agent`, the systemd unit and `/etc/tersh-agent.conf`, and starts the service.

Options live in `/etc/tersh-agent.conf` (`systemctl restart tersh-agent` after editing):

    TERSH_AGENT_ARGS=--discoverable            # answer LAN discovery
    TERSH_AGENT_ARGS=--interval 2              # sample every 2 s (1 to 60)

A plain binary (`tersh-agent-linux-<arch>`) is also published: `sudo ./tersh-agent install [--discoverable]` turns it into a service by itself.

## What it collects

CPU per core, memory (used, cache, swap), disks (every mount, cached 30 s), network per interface, temperatures, GPU (NVIDIA, via `nvidia-smi`), the 10 busiest processes, process count, running containers (when Docker is usable). It reads /proc and /sys and runs as an unprivileged dynamic systemd user with a hardened unit.

## Automatic discovery

With `--discoverable`, the agent answers a one-line UDP probe on port 47474, only from private addresses (at most one answer per second per requester), with: machine name, SSH port, OS name, agent version and the SSH host key fingerprint. In Tersh, press `D` in Servers (or Ctrl+P, "Discover Tersh agents"):

- Enter adds the machine and opens the authentication wizard, pre-filled.
- `A` adds every machine found (SSH agent authentication).
- `s` scans a network such as 192.168.1.0/24 when broadcast does not reach it.

At first connection Tersh compares the SSH fingerprint with the announced one and tells you whether they match. Discovery is not authenticated: the match is a hint and you still confirm the fingerprint yourself.

## Remove it

    curl -fsSL https://raw.githubusercontent.com/yo-le-zz/Tersh/main/scripts/install-agent.sh | sudo sh -s -- --uninstall

or `sudo tersh-agent uninstall`, or remove the package.
