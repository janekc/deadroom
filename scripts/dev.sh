#!/usr/bin/env bash
# One-shot dev loop: build the WASM client into worker/public/, then run `wrangler dev`
# (which compiles the Rust Worker + Durable Object via worker-build). Open two tabs at
# http://localhost:8787 to create and join a room.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
"$ROOT/scripts/build-web.sh"
cd "$ROOT/worker"
[ -d node_modules ] || npm install
exec npx wrangler dev "$@"
