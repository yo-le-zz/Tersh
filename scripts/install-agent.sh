#!/bin/sh
# Install the Tersh agent on a Linux server with one command (run as root):
#   curl -fsSL https://raw.githubusercontent.com/yo-le-zz/Tersh/main/scripts/install-agent.sh | sudo sh
#   ... | sudo sh -s -- --discoverable      also let Tersh find this machine on the network
#
# Options:
#   --version vX.Y.Z   a specific release (default: the latest)
#   --discoverable     answer LAN discovery (UDP 47474, private addresses only)
#   --binary           skip the .deb/.rpm package and install the plain binary
#   --uninstall        remove the agent
# With systemd, a .deb (apt-based systems) or .rpm (dnf/yum/zypper) package is
# installed, so the agent is a proper system service managed by your package manager.
set -eu

REPO="yo-le-zz/Tersh"
VERSION="${TERSH_VERSION:-}"
DISCOVERABLE=0
BINARY=0
UNINSTALL=0
while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION="${2:?--version needs a value}"; shift ;;
    --discoverable) DISCOVERABLE=1 ;;
    --binary) BINARY=1 ;;
    --uninstall) UNINSTALL=1 ;;
    -h|--help) sed -n '2,13p' "$0"; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

[ "$(uname -s)" = Linux ] || die "the agent runs on Linux servers"
[ "$(id -u)" = 0 ] || die "run as root: curl -fsSL <url> | sudo sh"

if [ "$UNINSTALL" = 1 ]; then
  if command -v tersh-agent >/dev/null 2>&1; then tersh-agent uninstall; else say "tersh-agent is not installed"; fi
  command -v dpkg >/dev/null 2>&1 && dpkg -s tersh-agent >/dev/null 2>&1 && dpkg -r tersh-agent
  command -v rpm >/dev/null 2>&1 && rpm -q tersh-agent >/dev/null 2>&1 && rpm -e tersh-agent
  exit 0
fi

case "$(uname -m)" in
  x86_64|amd64) ARCH=amd64; RPMARCH=x86_64 ;;
  aarch64|arm64) ARCH=arm64; RPMARCH=aarch64 ;;
  *) die "unsupported architecture $(uname -m)" ;;
esac

if command -v curl >/dev/null 2>&1; then
  fetch() { curl -fsSL "$1" -o "$2"; }
  fetch_stdout() { curl -fsSL "$1"; }
elif command -v wget >/dev/null 2>&1; then
  fetch() { wget -qO "$2" "$1"; }
  fetch_stdout() { wget -qO- "$1"; }
else
  die "curl or wget is required"
fi

if [ -z "$VERSION" ]; then
  VERSION="$(fetch_stdout "https://api.github.com/repos/$REPO/releases/latest" | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1)"
  [ -n "$VERSION" ] || die "cannot find the latest release"
fi
case "$VERSION" in v*) ;; *) VERSION="v$VERSION" ;; esac
NUM="${VERSION#v}"
BASE="${TERSH_BASE_URL:-https://github.com/$REPO/releases/download/$VERSION}"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT INT TERM

fetch "$BASE/SHA256SUMS" "$TMP/SHA256SUMS" || die "cannot download SHA256SUMS"
verify() {
  if command -v sha256sum >/dev/null 2>&1; then SUM="$(sha256sum "$TMP/$1" | cut -d' ' -f1)"
  else SUM="$(shasum -a 256 "$TMP/$1" | cut -d' ' -f1)"; fi
  WANT="$(awk -v f="$1" '$2 == f || $2 == "*" f {print $1; exit}' "$TMP/SHA256SUMS")"
  [ -n "$WANT" ] && [ "$SUM" = "$WANT" ] || die "checksum check failed for $1"
}

HAS_SYSTEMD=0
[ -d /run/systemd/system ] && HAS_SYSTEMD=1

if [ "$BINARY" = 0 ] && [ "$HAS_SYSTEMD" = 1 ] && command -v dpkg >/dev/null 2>&1; then
  F="tersh-agent_${NUM}_${ARCH}.deb"
  say "Installing the Tersh agent package ($F)..."
  fetch "$BASE/$F" "$TMP/$F" || die "download failed: $BASE/$F"
  verify "$F"
  DEBIAN_FRONTEND=noninteractive dpkg -i --force-confold "$TMP/$F"
  PACKAGED=1
elif [ "$BINARY" = 0 ] && [ "$HAS_SYSTEMD" = 1 ] && command -v rpm >/dev/null 2>&1; then
  F="tersh-agent-${NUM}-1.${RPMARCH}.rpm"
  say "Installing the Tersh agent package ($F)..."
  fetch "$BASE/$F" "$TMP/$F" || die "download failed: $BASE/$F"
  verify "$F"
  rpm -U --replacepkgs "$TMP/$F"
  PACKAGED=1
else
  F="tersh-agent-linux-$ARCH"
  say "Installing the Tersh agent binary ($F)..."
  fetch "$BASE/$F" "$TMP/$F" || die "download failed: $BASE/$F"
  verify "$F"
  chmod +x "$TMP/$F"
  if [ "$HAS_SYSTEMD" = 1 ]; then
    if [ "$DISCOVERABLE" = 1 ]; then "$TMP/$F" install --discoverable; else "$TMP/$F" install; fi
  else
    install -m 755 "$TMP/$F" /usr/local/bin/tersh-agent
    say "systemd was not detected: the binary is installed in /usr/local/bin/tersh-agent."
    say "Start it with your init system: tersh-agent run"
  fi
  PACKAGED=0
fi

if [ "$PACKAGED" = 1 ] && [ "$DISCOVERABLE" = 1 ]; then
  printf '# Written by the Tersh agent installer\nTERSH_AGENT_ARGS=--discoverable\n' > /etc/tersh-agent.conf
  systemctl restart tersh-agent
fi

say "Done. Check it with: tersh-agent status"
