#!/usr/bin/env bash
# Builds factory and factoryd and links them into a bin folder on your PATH.
#
# Usage: ./scripts/install.sh [--release] [--bin-dir <dir>] [--command] [--start]
#
#   --release       Build and link the release profile instead of debug.
#   --bin-dir <dir> Where to put the links. Default: ~/.local/bin.
#   --command       Also run `factory install` to write the /factory command.
#   --start         Also start factoryd in the background if it is not running.
#
# The links point into target/<profile>/, so a rebuild updates them. Run this
# script again after moving the checkout. See docs/guides/getting-started.md.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

PROFILE="debug"
BUILD_ARGS=()
BIN_DIR="$HOME/.local/bin"
WRITE_COMMAND=0
START_DAEMON=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --release)
      PROFILE="release"
      BUILD_ARGS+=(--release)
      ;;
    --bin-dir)
      [[ $# -ge 2 ]] || { echo "error: --bin-dir needs a folder" >&2; exit 2; }
      BIN_DIR="$2"
      shift
      ;;
    --command) WRITE_COMMAND=1 ;;
    --start) START_DAEMON=1 ;;
    -h|--help)
      sed -n '2,13p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "error: unknown option: $1" >&2
      exit 2
      ;;
  esac
  shift
done

echo "==> Building ($PROFILE)"
# The guarded form keeps an empty array safe under set -u on bash older than 4.4.
./scripts/build.sh ${BUILD_ARGS[@]+"${BUILD_ARGS[@]}"}

echo "==> Linking into $BIN_DIR"
mkdir -p "$BIN_DIR"
for bin in factory factoryd; do
  src="$REPO_ROOT/target/$PROFILE/$bin"
  [[ -x "$src" ]] || { echo "error: $src was not built" >&2; exit 1; }
  ln -sf "$src" "$BIN_DIR/$bin"
  echo "linked $BIN_DIR/$bin -> $src"
done

case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *)
    echo "warning: $BIN_DIR is not on your PATH." >&2
    echo "Add this line to ~/.bashrc or ~/.zshrc and open a new terminal:" >&2
    echo "  export PATH=\"$BIN_DIR:\$PATH\"" >&2
    ;;
esac

# Use the fresh binaries directly, since PATH may not be updated yet.
FACTORY="$BIN_DIR/factory"
FACTORYD="$BIN_DIR/factoryd"

if [[ "$WRITE_COMMAND" -eq 1 ]]; then
  echo "==> Installing the /factory command"
  "$FACTORY" install
fi

if [[ "$START_DAEMON" -eq 1 ]]; then
  if "$FACTORYD" is-running; then
    echo "factoryd is already running."
  else
    echo "==> Starting factoryd"
    FACTORY_HOME_DIR="${FACTORY_HOME:-$HOME/.factory}"
    mkdir -p "$FACTORY_HOME_DIR"
    nohup "$FACTORYD" run >> "$FACTORY_HOME_DIR/factoryd.log" 2>&1 &
    sleep 1
    if "$FACTORYD" is-running; then
      echo "factoryd started. Log: $FACTORY_HOME_DIR/factoryd.log"
    else
      echo "error: factoryd did not start, see $FACTORY_HOME_DIR/factoryd.log" >&2
      exit 1
    fi
  fi
fi

echo "==> Done"
"$FACTORY" --version
echo "Next: register a repo with \`factory project add . --preset rust\`."
