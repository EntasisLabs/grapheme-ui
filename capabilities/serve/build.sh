#!/usr/bin/env bash
# Build the self-contained `serve` capability bundle:
# - Syncs `catalog/v2.json` from `crates/grapheme-ui/catalog/v2.json`
# - Builds compiler-free `serve_ssr.wasm` (`wasm32-wasip1`, ~1.2 MB)
# - Builds slim MIR-only browser hydrator `assets/pkg/hydrate_slim.{js,wasm}` (~520 KB gz)
# - With `--pack`: creates `dist/grapheme-serve-<version>.tar.gz` + `SHA256SUMS`
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
CAP_DIR="$ROOT/capabilities/serve"
cd "$ROOT"

PACK=0
WITH_FULL_HYDRATOR=0
for arg in "$@"; do
  case "$arg" in
    --pack) PACK=1 ;;
    --with-full-hydrator) WITH_FULL_HYDRATOR=1 ;;
    *) echo "Unknown flag: $arg" >&2; exit 2 ;;
  esac
done

mkdir -p "$CAP_DIR/catalog" "$CAP_DIR/assets/pkg"
cp "$ROOT/crates/grapheme-ui/catalog/v2.json" "$CAP_DIR/catalog/v2.json"

echo "Building serve_ssr.wasm (wasm32-wasip1)..."
cargo build -p grapheme-serve-ssr --release --target wasm32-wasip1
OUT="$CAP_DIR/serve_ssr.wasm"
cp "$ROOT/target/wasm32-wasip1/release/serve_ssr.wasm" "$OUT"
if command -v wasm-strip >/dev/null 2>&1; then
  wasm-strip "$OUT"
fi

echo "Building slim MIR-only hydrator (wasm32-unknown-unknown)..."
cargo build -p hydrate-web --lib --no-default-features --target wasm32-unknown-unknown --release
wasm-bindgen --target web --no-typescript \
  --out-name hydrate_slim \
  --out-dir "$CAP_DIR/assets/pkg" \
  "$ROOT/target/wasm32-unknown-unknown/release/hydrate_web.wasm"

if [ "$WITH_FULL_HYDRATOR" = "1" ]; then
  echo "Building full compiler hydrator (wasm32-unknown-unknown)..."
  cargo build -p hydrate-web --lib --target wasm32-unknown-unknown --release
  wasm-bindgen --target web --no-typescript \
    --out-name hydrate_web \
    --out-dir "$CAP_DIR/assets/pkg" \
    "$ROOT/target/wasm32-unknown-unknown/release/hydrate_web.wasm"
fi

ls -lh "$OUT" "$CAP_DIR/assets/pkg/"

if [ "$PACK" = "1" ]; then
  VERSION="$(python3 -c 'import json; print(json.load(open("capabilities/serve/capability.json"))["version"])')"
  DIST="$CAP_DIR/dist"
  STAGE="$DIST/grapheme-serve-$VERSION"
  rm -rf "$STAGE"
  mkdir -p "$STAGE"
  cp "$CAP_DIR/capability.json" "$CAP_DIR/serve.gr" "$CAP_DIR/README.md" "$CAP_DIR/serve_ssr.wasm" "$STAGE/"
  cp -R "$CAP_DIR/catalog" "$CAP_DIR/assets" "$CAP_DIR/templates" "$STAGE/"
  ARCHIVE="$DIST/grapheme-serve-$VERSION.tar.gz"
  tar -czf "$ARCHIVE" -C "$DIST" "grapheme-serve-$VERSION"
  (cd "$DIST" && sha256sum "grapheme-serve-$VERSION.tar.gz" > SHA256SUMS)
  rm -rf "$STAGE"
  echo "Packed: $ARCHIVE"
  cat "$DIST/SHA256SUMS"
fi
