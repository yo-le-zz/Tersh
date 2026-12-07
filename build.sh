#!/usr/bin/env bash
# Tersh build + package script (Linux and macOS).
#   ./build.sh                 checks, release build, packages in ./dist
#   ./build.sh --skip-checks   skip fmt/clippy/tests
#   ./build.sh --target <triple>
set -euo pipefail
cd "$(dirname "$0")"

SKIP_CHECKS=0
TARGET=""
while [ $# -gt 0 ]; do
  case "$1" in
    --skip-checks) SKIP_CHECKS=1 ;;
    --target) TARGET="${2:?--target needs a value}"; shift ;;
    -h|--help) sed -n '2,5p' "$0"; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done

VERSION="$(awk '
  /^\[workspace.package\]/ { found=1; next }
  /^\[/ { if (found) exit }
  found && /^version[[:space:]]*=/ {
    gsub(/"/, "", $3)
    print $3
    exit
  }
' Cargo.toml)"
[ -n "$VERSION" ] || { echo "cannot read version from Cargo.toml" >&2; exit 1; }
OS="$(uname -s | tr '[:upper:]' '[:lower:]')"
ARCH="$(uname -m)"
case "$ARCH" in x86_64|amd64) ARCH=amd64 ;; aarch64|arm64) ARCH=arm64 ;; esac

TARGET_ARGS=()
BIN_DIR="target/release"

if [ -n "$TARGET" ]; then
  TARGET_ARGS=(--target "$TARGET")
  BIN_DIR="target/$TARGET/release"
fi

echo "==> Tersh v$VERSION ($OS/$ARCH)"
if [ "$SKIP_CHECKS" -eq 0 ]; then
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets --locked -- -D warnings
  cargo test --workspace --locked
fi
cargo build --release --locked -p tersh ${TARGET_ARGS[@]+"${TARGET_ARGS[@]}"}
if [ "$OS" = "linux" ]; then cargo build --release --locked -p tersh-agent ${TARGET_ARGS[@]+"${TARGET_ARGS[@]}"}; fi

DIST="dist"
rm -rf "$DIST"; mkdir -p "$DIST"
NAME="tersh-v$VERSION-$OS-$ARCH"

# Portable archive
STAGE="$(mktemp -d)/$NAME"
mkdir -p "$STAGE"
cp "$BIN_DIR/tersh" README.md LICENSE CHANGELOG.md "$STAGE/"
tar -C "$(dirname "$STAGE")" -czf "$DIST/$NAME.tar.gz" "$NAME"

if [ "$OS" = "linux" ]; then
  # The remote agent is distributed separately from the client.
  cp "$BIN_DIR/tersh-agent" "$DIST/tersh-agent-linux-$ARCH"
  if command -v cargo-deb >/dev/null; then
    cargo deb -p tersh --no-build --no-strip ${TARGET:+--target "$TARGET"} -o "$DIST/tersh_${VERSION}_${ARCH}.deb"
  else echo "skip .deb: cargo install cargo-deb"; fi
  if command -v cargo-generate-rpm >/dev/null; then
    cargo generate-rpm -p crates/tersh-tui ${TARGET:+--target "$TARGET"} -o "$DIST/tersh-$VERSION-1.$( [ "$ARCH" = amd64 ] && echo x86_64 || echo aarch64 ).rpm"
  else echo "skip .rpm: cargo install cargo-generate-rpm"; fi
  if command -v makepkg >/dev/null && [ -z "$TARGET" ]; then
    echo "Arch: use packaging/arch/PKGBUILD (makepkg -si)"
  fi
fi

if [ "$OS" = "darwin" ]; then
  APP="$DIST/Tersh.app"
  mkdir -p "$APP/Contents/MacOS"
  cp "$BIN_DIR/tersh" "$APP/Contents/MacOS/tersh"
  # The .app launches Terminal.app because Tersh is a terminal program.
  cat > "$APP/Contents/MacOS/Tersh" <<LAUNCH
#!/bin/bash
DIR="\$(cd "\$(dirname "\$0")" && pwd)"
osascript -e "tell application \"Terminal\" to do script \"'\$DIR/tersh'\"" -e 'tell application "Terminal" to activate'
LAUNCH
  chmod +x "$APP/Contents/MacOS/Tersh"
  cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Tersh</string>
<key>CFBundleIdentifier</key><string>io.github.yo-le-zz.tersh</string>
<key>CFBundleVersion</key><string>$VERSION</string>
<key>CFBundleShortVersionString</key><string>$VERSION</string>
<key>CFBundleExecutable</key><string>Tersh</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
PLIST
  hdiutil create -volname "Tersh $VERSION" -srcfolder "$APP" -ov -format UDZO "$DIST/Tersh-$VERSION-$ARCH.dmg"
  rm -rf "$APP"
fi

( cd "$DIST" && if command -v sha256sum >/dev/null; then sha256sum * > SHA256SUMS; else shasum -a 256 * > SHA256SUMS; fi )
echo "==> Artifacts in $DIST:"; ls -1 "$DIST"
