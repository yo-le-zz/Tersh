#!/bin/sh
# Install Tersh (Linux and macOS) with one command:
#   curl -fsSL https://raw.githubusercontent.com/yo-le-zz/Tersh/main/scripts/install.sh | sh
#
# Options (add them after `sh -s --`):
#   --version vX.Y.Z   install a specific release (default: the latest)
#   --dir DIR          install into DIR (default: /usr/local/bin, or ~/.local/bin without sudo)
# The download is verified against the SHA256SUMS published with the release.
set -eu

REPO="yo-le-zz/Tersh"
VERSION="${TERSH_VERSION:-}"
DIR=""

while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION="${2:?--version needs a value}"; shift ;;
    --dir) DIR="${2:?--dir needs a value}"; shift ;;
    -h|--help) sed -n '2,9p' "$0"; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

# --- platform
case "$(uname -s)" in
  Linux) OS=linux ;;
  Darwin) OS=darwin ;;
  *) die "unsupported system $(uname -s): on Windows use scripts/install.ps1" ;;
esac
case "$(uname -m)" in
  x86_64|amd64) ARCH=amd64 ;;
  aarch64|arm64) ARCH=arm64 ;;
  *) die "unsupported architecture $(uname -m)" ;;
esac
if [ "$OS" = darwin ] && [ "$ARCH" = arm64 ]; then
  ARCH=amd64
  say "Note: Tersh is built for Intel Macs; it runs on Apple Silicon through Rosetta 2."
fi

# --- download helpers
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
  [ -n "$VERSION" ] || die "cannot find the latest release (is there a published release yet?)"
fi
case "$VERSION" in v*) ;; *) VERSION="v$VERSION" ;; esac

NAME="tersh-$VERSION-$OS-$ARCH"
# TERSH_BASE_URL lets you install from a mirror (or a local test server).
BASE="${TERSH_BASE_URL:-https://github.com/$REPO/releases/download/$VERSION}"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT INT TERM

say "Downloading Tersh $VERSION for $OS/$ARCH..."
fetch "$BASE/$NAME.tar.gz" "$TMP/$NAME.tar.gz" || die "download failed: $BASE/$NAME.tar.gz"
fetch "$BASE/SHA256SUMS" "$TMP/SHA256SUMS" || die "cannot download SHA256SUMS"

# --- verify
if command -v sha256sum >/dev/null 2>&1; then SUM="$(sha256sum "$TMP/$NAME.tar.gz" | cut -d' ' -f1)"
elif command -v shasum >/dev/null 2>&1; then SUM="$(shasum -a 256 "$TMP/$NAME.tar.gz" | cut -d' ' -f1)"
else die "sha256sum or shasum is required to verify the download"; fi
WANT="$(awk -v f="$NAME.tar.gz" '$2 == f || $2 == "*" f {print $1; exit}' "$TMP/SHA256SUMS")"
[ -n "$WANT" ] || die "$NAME.tar.gz is not listed in SHA256SUMS"
[ "$SUM" = "$WANT" ] || die "checksum mismatch: the download is corrupted or has been tampered with"
say "Checksum verified."
# The checksum file comes from the same place as the download; the signed
# provenance does not. It is checked when the GitHub CLI is available.
if [ -z "${TERSH_BASE_URL:-}" ] && command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1; then
  if gh attestation verify "$TMP/$NAME.tar.gz" --repo "$REPO" >/dev/null 2>&1; then
    say "Signature verified."
  elif [ "${TERSH_SKIP_ATTESTATION:-0}" = 1 ]; then
    say "Warning: signature not verified (skipped on request)."
  else
    die "the signed provenance cannot be verified (set TERSH_SKIP_ATTESTATION=1 for releases older than 1.0.2)"
  fi
else
  say "Note: install the GitHub CLI and sign in to also verify the release signature."
fi

tar -xzf "$TMP/$NAME.tar.gz" -C "$TMP"
BIN="$TMP/$NAME/tersh"
[ -f "$BIN" ] || die "the archive does not contain the tersh executable"

# --- install
SUDO=""
if [ -z "$DIR" ]; then
  if [ "$(id -u)" = 0 ] || [ -w /usr/local/bin ]; then DIR=/usr/local/bin
  elif command -v sudo >/dev/null 2>&1; then DIR=/usr/local/bin; SUDO=sudo
  else DIR="$HOME/.local/bin"; fi
fi
# A directory we cannot write to needs sudo (unless we are root).
if [ -z "$SUDO" ] && [ "$(id -u)" != 0 ] && [ -d "$DIR" ] && [ ! -w "$DIR" ]; then SUDO=sudo; fi
$SUDO mkdir -p "$DIR"
$SUDO install -m 755 "$BIN" "$DIR/tersh"
say "Installed $DIR/tersh"
case ":$PATH:" in *":$DIR:"*) ;; *) say "Add $DIR to your PATH to run 'tersh' from anywhere." ;; esac
"$DIR/tersh" --version || true
