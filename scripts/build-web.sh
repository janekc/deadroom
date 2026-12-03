#!/usr/bin/env bash
# Build the browser client and assemble worker/public/ (served by Workers Static Assets).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
cargo build -p client --target wasm32-unknown-unknown --release
PUB="$ROOT/worker/public"
mkdir -p "$PUB"
cp target/wasm32-unknown-unknown/release/client.wasm "$PUB/client.wasm"
cp crates/client/web/index.html crates/client/web/net_bridge.js "$PUB/"
# macroquad's JS loader, taken from the local cargo registry copy (no network fetch)
MQ_DIR="$(cargo metadata --format-version 1 | python3 -I -c 'import json,sys,os; d=json.load(sys.stdin); print(next(os.path.dirname(p["manifest_path"]) for p in d["packages"] if p["name"]=="macroquad"))')"
cp "$MQ_DIR/js/mq_js_bundle.js" "$PUB/mq_js_bundle.js"
echo "web client assembled in $PUB"
