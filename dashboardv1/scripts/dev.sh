#!/usr/bin/env bash
# Starts Vite and the Caddy dev proxy. Open http://127.0.0.1:5174/ and run the Rust dashboard
# yourself on DASH_PORT (default 8765), for example with `--home ~/.factory`.
set -eu

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
app="$(cd "$here/.." && pwd)"

export PROXY_PORT="${PROXY_PORT:-5174}"
export DASH_PORT="${DASH_PORT:-8765}"
export VITE_PORT="${VITE_PORT:-5173}"

vite_pid=""
cleanup() {
  if [ -n "$vite_pid" ]; then kill "$vite_pid" 2>/dev/null; fi
}
trap cleanup EXIT

bun run --cwd "$app" dev --host 127.0.0.1 --port "$VITE_PORT" --strictPort &
vite_pid=$!

echo "dev page: http://127.0.0.1:$PROXY_PORT/ (Vite on $VITE_PORT, dashboard on $DASH_PORT)"
caddy run --config "$app/Caddyfile" --adapter caddyfile
