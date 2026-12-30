#!/usr/bin/env bash
# Clears old build files of the driver crates and builds factory and factoryd again.
#
# Usage: ./scripts/clean-build.sh
#
# Every new version number leaves a full set of old files in target/debug.
# Run this after a version change, when no factory job is running.
#
# It stops when a program from target/debug is running. A cargo build that is
# running in this folder finishes first, because cargo clean waits for it.
# Compiled dependencies are kept, so the new build is short.

set -euo pipefail

if [[ $# -gt 0 ]]; then
    sed -n '2,12p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
    [[ "$1" == "-h" || "$1" == "--help" ]] && exit 0
    exit 2
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
cd "$REPO_ROOT"
OUT="$REPO_ROOT/target/debug"

# Prints the ids of the programs that run from target/debug.
running_programs() {
    local link exe
    if [[ -d /proc/self ]]; then
        # The link still names the file after a rebuild has replaced it.
        for link in /proc/[0-9]*/exe; do
            exe="$(readlink "$link" 2>/dev/null)" || continue
            if [[ "$exe" == "$OUT/"* ]]; then
                link="${link#/proc/}"
                echo "${link%/exe}"
            fi
        done
    else
        # macOS has no /proc. This lists the program files that are in use.
        lsof -a -d txt -Fpn 2>/dev/null | awk -v out="n$OUT/" '
            /^p/ { pid = substr($0, 2) }
            index($0, out) == 1 { print pid }
        ' | sort -u
    fi
}

pids="$(running_programs)"
if [[ -n "$pids" ]]; then
    echo "error: these programs run from $OUT, so nothing was cleared:" >&2
    for pid in $pids; do
        ps -o pid=,args= -p "$pid" >&2 || true
    done
    echo "Wait for the factory jobs, stop factoryd with 'factoryd stop', and try again." >&2
    exit 1
fi

# The member list comes from Cargo.toml, so a new crate needs no change here.
PKG_ARGS=()
while read -r crate; do
    PKG_ARGS+=(-p "$crate")
done < <(sed -n 's|^ *"crates/\([^"]*\)",*$|\1|p' Cargo.toml)
if [[ ${#PKG_ARGS[@]} -eq 0 ]]; then
    echo "error: no crates found in Cargo.toml" >&2
    exit 1
fi

# Code that does not compile would leave the factory without its programs.
echo "==> Checking that the code compiles"
cargo check -j4 -p factory-cli -p factory-supervisor

before="$(du -sh target | cut -f1)"
echo "==> Clearing old build files"
cargo clean "${PKG_ARGS[@]}"

echo "==> Building factory and factoryd"
if ! ./scripts/build.sh; then
    echo "error: the build failed, so factory and factoryd are missing. Run ./scripts/build.sh again." >&2
    exit 1
fi

echo "==> Done: target was $before and is now $(du -sh target | cut -f1)"
