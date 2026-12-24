#!/usr/bin/env bash
# Build the self-contained `desktop` capability for the machine running this:
# - Copies `catalog/v2.json` from `capabilities/serve/catalog/v2.json`
#   (kept in sync with the element registry by `cargo test`)
# - Builds the native window host into `bin/`
# - With `--pack`: creates `dist/grapheme-desktop-<version>-<target>.tar.gz`
#   and `dist/SHA256SUMS`
#
# Unlike `serve`, the bundle holds a native binary, so each archive runs on
# one target only.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
CAP_DIR="$ROOT/capabilities/desktop"
cd "$ROOT"

PACK=0
for arg in "$@"; do
  case "$arg" in
    --pack) PACK=1 ;;
    *) echo "Unknown flag: $arg" >&2; exit 2 ;;
  esac
done

TARGET="$(rustc -vV | sed -n 's/^host: //p')"
EXE=""
case "$TARGET" in *windows*) EXE=".exe" ;; esac

echo "Building grapheme-desktop ($TARGET)..."
cargo build --locked -p grapheme-desktop-host --release --features desktop
mkdir -p "$CAP_DIR/bin" "$CAP_DIR/catalog"
cp "$ROOT/capabilities/serve/catalog/v2.json" "$CAP_DIR/catalog/v2.json"
BIN="grapheme-desktop$EXE"
cp "${CARGO_TARGET_DIR:-$ROOT/target}/release/$BIN" "$CAP_DIR/bin/$BIN"
if [ -n "$EXE" ]; then
  # `capability.json` names the binary without a suffix, and the mount loader
  # requires that exact file. The packed manifest below names the .exe.
  cp "$CAP_DIR/bin/$BIN" "$CAP_DIR/bin/grapheme-desktop"
elif command -v strip >/dev/null 2>&1; then
  strip "$CAP_DIR/bin/$BIN"
fi
ls -lh "$CAP_DIR/bin/"

if [ "$PACK" = "1" ]; then
  VERSION="$(sed -n 's/.*"version"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$CAP_DIR/capability.json" | head -n1)"
  NAME="grapheme-desktop-$VERSION-$TARGET"
  DIST="$CAP_DIR/dist"
  STAGE="$DIST/$NAME"
  rm -rf "$STAGE"
  mkdir -p "$STAGE/bin"
  sed "s|\"bin/grapheme-desktop\"|\"bin/$BIN\"|" "$CAP_DIR/capability.json" > "$STAGE/capability.json"
  cp "$CAP_DIR/README.md" "$ROOT/LICENSE" "$STAGE/"
  cp "$CAP_DIR/bin/$BIN" "$STAGE/bin/"
  cp -R "$CAP_DIR/catalog" "$CAP_DIR/templates" "$STAGE/"
  tar -czf "$DIST/$NAME.tar.gz" -C "$DIST" "$NAME"
  rm -rf "$STAGE"
  if command -v sha256sum >/dev/null 2>&1; then SHA=(sha256sum); else SHA=(shasum -a 256); fi
  (cd "$DIST" && "${SHA[@]}" "$NAME.tar.gz" > SHA256SUMS)
  echo "Packed: $DIST/$NAME.tar.gz"
  cat "$DIST/SHA256SUMS"
fi
