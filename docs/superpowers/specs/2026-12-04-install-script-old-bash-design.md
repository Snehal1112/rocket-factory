# install.sh runs on bash older than 4.4

Date: 2026-12-04. Item 3 of the 2026-12-04 adviser review of the uncommitted scripts. Three advisers (performance, security, docs) found the same bug.

## Intent

`scripts/install.sh` declares `BUILD_ARGS=()` and later runs `./scripts/build.sh "${BUILD_ARGS[@]}"` (line 51). In the default debug mode the array is empty. With `set -u`, bash before 4.4 treats an empty array expansion as an unbound variable and aborts with "unbound variable". macOS ships bash 3.2, and CLAUDE.md says the repo supports macOS, so a default `./scripts/install.sh` fails there before it builds anything.

Success: `./scripts/install.sh` with no `--release` builds and links on bash 3.2 and on current bash. Behaviour on bash 4.4 and later does not change.

## Goals

1. The empty-array expansion is safe under `set -u` on every bash the repo supports.
2. `--release` still passes `--release` to `scripts/build.sh`.
3. No other script has the same pattern.

## Non-goals

- Refusing to overwrite a real binary with `ln -sf`, the `sleep 1` race after starting `factoryd`, and the indent width. These are separate low items.
- Dropping `set -u` or the `BUILD_ARGS` array.
- Adding the docs shortcut for the scripts (item 5 of the review).

## Design

Expand the array with the guarded form `${BUILD_ARGS[@]+"${BUILD_ARGS[@]}"}`. It expands to nothing when the array is empty or unset and to the quoted elements otherwise. It works on bash 3.2 and later. It beats always passing a profile flag, because `build.sh` would then need a `--debug` flag it does not have.

## Checks

- A shell one-liner reproduces the pattern under `set -u` with an empty array and passes with the guarded form.
- `bash -n scripts/install.sh` parses.
- `shellcheck scripts/install.sh scripts/build.sh` reports nothing new, when `shellcheck` is installed.
- `grep -n '\[@\]' scripts/*.sh` shows no other unguarded expansion of a possibly empty array.
- `./scripts/install.sh --help` still prints the usage.
