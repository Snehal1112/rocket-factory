#!/usr/bin/env bash
# End-to-end check of the React frontend (--ui v1) in root and home mode, plus the Caddy dev proxy.
set -u

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
tool="$(cd "$here/.." && pwd)"
repo_root="$(cd "$tool/.." && pwd)"
ui="$repo_root/dashboardv1"

tmp="$(mktemp -d "${TMPDIR:-/tmp}/factory-smoke-v1.XXXXXX")"
fd_pid=""
srv_pid=""
proxy_pid=""
fails=0
cleanup() {
  for pid in "$proxy_pid" "$srv_pid" "$fd_pid"; do
    if [ -n "$pid" ]; then kill "$pid" 2>/dev/null; fi
  done
  pkill -f "$tmp/stub" 2>/dev/null
  if [ "$fails" -ne 0 ]; then
    for f in server-root.log server-home.log factoryd.log caddy.log; do
      if [ -f "$tmp/$f" ]; then echo "--- $f ---"; cat "$tmp/$f"; fi
    done
  fi
  rm -rf "$tmp"
}
trap cleanup EXIT

pass() { echo "PASS: $1"; }
fail() { echo "FAIL: $1"; fails=$((fails + 1)); }
check() {
  local description="$1"
  shift
  if "$@" >/dev/null 2>&1; then pass "$description"; else fail "$description"; fi
}
status() { curl -s -o /dev/null -w '%{http_code}' "$@"; }
expect_status() {
  local description="$1" want="$2"
  shift 2
  local got
  got="$(status "$@")"
  if [ "$got" = "$want" ]; then pass "$description"; else fail "$description (got $got, want $want)"; fi
}

free_port() {
  local candidate
  for _ in $(seq 1 50); do
    candidate=$((20000 + RANDOM % 20000))
    if ! (exec 3<>"/dev/tcp/127.0.0.1/$candidate") 2>/dev/null; then
      echo "$candidate"
      return 0
    fi
  done
  return 1
}

wait_for() {
  for _ in $(seq 1 100); do
    if curl -fs "$1" >/dev/null 2>&1; then return 0; fi
    sleep 0.1
  done
  return 1
}

# The frontend is built first, then the dashboard is rebuilt so build.rs embeds dist/.
bun run --cwd "$ui" build >"$tmp/bun.log" 2>&1 || { cat "$tmp/bun.log"; echo "FAIL: build dashboardv1"; exit 1; }
cargo build -j4 --manifest-path "$tool/Cargo.toml" -q || { echo "FAIL: build dashboard"; exit 1; }
cargo build -j4 -p factory-cli -p factory-supervisor -q --manifest-path "$repo_root/Cargo.toml" || { echo "FAIL: build factory"; exit 1; }
server_bin="$tool/target/debug/factory-server"
factory_bin="$repo_root/target/debug/factory"
factoryd_bin="$repo_root/target/debug/factoryd"
if ! command -v caddy >/dev/null 2>&1; then echo "FAIL: caddy is not installed"; exit 1; fi

asset="$(grep -o '/assets/[A-Za-z0-9._-]*\.js' "$ui/dist/index.html" | head -1)"
if [ -z "$asset" ]; then echo "FAIL: no hashed script in dist/index.html"; exit 1; fi

# Checks the page, a hashed asset, the 404 of an old asset and the state shape for one running server.
check_frontend() {
  local mode="$1" url="$2"
  expect_status "$mode: / is 200" 200 "$url/"
  check "$mode: / carries the CSP header" bash -c "curl -sI $url/ | grep -i '^content-security-policy:' | grep -q \"default-src 'self'\""
  expect_status "$mode: a hashed asset is 200" 200 "$url$asset"
  expect_status "$mode: /app.js is 404" 404 "$url/app.js"
  check "$mode: /api/state has the old shape" bash -c "curl -fs $url/api/state | jq -e '(.jobs | type) == \"array\" and (.specs | type) == \"array\" and has(\"generated_at\") and has(\"skipped_lines\") and has(\"unassigned_agents\")'"
}

# Root mode: the demo seed. Root mode has no token, so the token checks run in home mode below.
"$here/seed-demo.sh" "$tmp/root" >/dev/null 2>&1 || { echo "FAIL: seed demo root"; exit 1; }
root_port="$(free_port)" || { echo "FAIL: no free port"; exit 1; }
"$server_bin" --root "$tmp/root" --port "$root_port" --ui v1 >"$tmp/server-root.log" 2>&1 &
srv_pid=$!
wait_for "http://127.0.0.1:$root_port/healthz" || fail "root mode: the server started"
check_frontend "root" "http://127.0.0.1:$root_port"
kill "$srv_pid" 2>/dev/null
srv_pid=""

# Home mode: a real factoryd in a scratch home with a stub for `factory`.
export FACTORY_HOME="$tmp/home"
export GIT_AUTHOR_NAME=smoke GIT_AUTHOR_EMAIL=smoke@example.com GIT_COMMITTER_NAME=smoke GIT_COMMITTER_EMAIL=smoke@example.com
mkdir -p "$FACTORY_HOME"
cat >"$tmp/stub" <<'STUB'
#!/usr/bin/env bash
if [ "${1:-}" = "--project" ]; then shift 2; fi
if [ "${1:-}" = "new" ]; then echo "created job 001 in stub"; exit 0; fi
sleep 20
STUB
chmod +x "$tmp/stub"
mkdir -p "$tmp/repos/alpha"
git -C "$tmp/repos/alpha" init -q -b main
echo alpha >"$tmp/repos/alpha/README.md"
git -C "$tmp/repos/alpha" add README.md
git -C "$tmp/repos/alpha" commit -q -m init
"$factory_bin" project add "$tmp/repos/alpha" --preset rust --name alpha >/dev/null || { echo "FAIL: project add"; exit 1; }

api_port="$(free_port)" || { echo "FAIL: no free port"; exit 1; }
printf 'listen = "127.0.0.1:%s"\n' "$api_port" >"$FACTORY_HOME/config.toml"
FACTORY_BIN="$tmp/stub" "$factoryd_bin" run >"$tmp/factoryd.log" 2>&1 &
fd_pid=$!
for _ in $(seq 1 100); do
  if [ -f "$FACTORY_HOME/api.token" ] && (exec 3<>"/dev/tcp/127.0.0.1/$api_port") 2>/dev/null; then break; fi
  sleep 0.1
done
token="$(cat "$FACTORY_HOME/api.token" 2>/dev/null)"
if [ -z "$token" ]; then echo "FAIL: factoryd wrote no token"; exit 1; fi

port="$(free_port)" || { echo "FAIL: no free port"; exit 1; }
url="http://127.0.0.1:$port"
"$server_bin" --home "$FACTORY_HOME" --api "127.0.0.1:$api_port" --port "$port" --ui v1 >"$tmp/server-home.log" 2>&1 &
srv_pid=$!
wait_for "$url/healthz" || fail "home mode: the server started"
check "home: /api/projects lists the project" bash -c "curl -fs $url/api/projects | jq -e 'map(.name) == [\"alpha\"]'"
check "home: the project state has the old shape" bash -c "curl -fs $url/api/projects/alpha/state | jq -e '(.jobs | type) == \"array\" and has(\"generated_at\")'"
check "home: the token is in no page, asset or reply" bash -c "! (curl -fs $url/ $url$asset $url/api/projects $url/api/projects/alpha/state $url/api/usage $url/api/version | grep -q '$token')"
check "home: the response headers do not carry the token" bash -c "! (curl -sI $url/ $url$asset $url/api/projects | grep -q '$token')"
expect_status "home: / is 200" 200 "$url/"
expect_status "home: /app.js is 404" 404 "$url/app.js"
check "home: / carries the CSP header" bash -c "curl -sI $url/ | grep -i '^content-security-policy:' | grep -q \"default-src 'self'\""

# The dev proxy: Caddy in front of the dashboard. Non-API paths go to the same server, which is enough here.
proxy_port="$(free_port)" || { echo "FAIL: no free port"; exit 1; }
proxy="http://127.0.0.1:$proxy_port"
PROXY_PORT="$proxy_port" DASH_PORT="$port" VITE_PORT="$port" caddy run --config "$ui/Caddyfile" --adapter caddyfile >"$tmp/caddy.log" 2>&1 &
proxy_pid=$!
wait_for "$proxy/healthz" || fail "the dev proxy started"

body='{"spec":"/etc/hostname","plans":"'"$tmp"'","run":true}'
write() {
  curl -s -o /dev/null -w '%{http_code}' -X POST -H 'Content-Type: text/plain' "$@" -d "$body"
}
direct="$(write -H "Origin: $url" "$url/api/projects/alpha/jobs")"
same="$(write -H "Origin: $proxy" "$proxy/api/projects/alpha/jobs")"
if [ -n "$direct" ] && [ "$direct" != "000" ] && [ "$direct" = "$same" ]; then
  pass "a_same_origin_write_through_the_proxy_matches_direct ($direct)"
else
  fail "a_same_origin_write_through_the_proxy_matches_direct (direct $direct, proxy $same)"
fi
got="$(write -H 'Origin: http://evil.example' "$proxy/api/projects/alpha/jobs")"
if [ "$got" = "403" ]; then pass "a_foreign_origin_write_through_the_proxy_is_403"; else fail "a_foreign_origin_write_through_the_proxy_is_403 (got $got)"; fi
got="$(write -H "Origin: $proxy" -H 'Host: evil.example' "$proxy/api/projects/alpha/jobs")"
if [ "$got" = "403" ]; then pass "a_foreign_host_write_through_the_proxy_is_403"; else fail "a_foreign_host_write_through_the_proxy_is_403 (got $got)"; fi
expect_status "a read through the proxy works" 200 "$proxy/api/projects"
check "the proxy does not leak the token" bash -c "! (curl -sI $proxy/api/projects $proxy/ | grep -q '$token') && ! (curl -fs $proxy/api/projects | grep -q '$token')"

if [ "$fails" -eq 0 ]; then echo "all passed"; else echo "$fails failed"; fi
exit $((fails > 0))
