#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT_DIR"

RUSTFLAGS="-C strip=symbols -C opt-level=s" \
  cargo build -p grapheme-serve-ssr --target wasm32-wasip1 --release
cp target/wasm32-wasip1/release/serve_ssr.wasm capabilities/serve/serve_ssr.wasm
ls -lh capabilities/serve/serve_ssr.wasm
