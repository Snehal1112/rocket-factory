#!/usr/bin/env bash
# Builds the factory CLI and the factoryd supervisor (debug profile).
#
# Usage: ./scripts/build.sh
#
# Binaries land in target/debug/ as `factory` and `factoryd`.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

cargo build -j4 -p factory-cli -p factory-supervisor "$@"
