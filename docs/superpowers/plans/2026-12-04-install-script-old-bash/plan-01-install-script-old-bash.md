# Install Script Old Bash Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **Spec:** docs/superpowers/specs/2026-12-04-install-script-old-bash-design.md

**Goal:** `scripts/install.sh` passes its build arguments to `scripts/build.sh` without tripping `set -u` on bash older than 4.4.

**Commit:** fix(scripts): guard the empty build args in install.sh

**Architecture:** One expansion in `install.sh` changes to the guarded form. There is no test framework for the scripts, so the checks are shell commands that reproduce the failure pattern and parse the script.

**Tech Stack:** Bash.

## Global Constraints

- The script keeps `set -euo pipefail` and the `BUILD_ARGS` array.
- `--release` still adds `--release` to the build call.
- Shell comments are short full sentences ending with punctuation. No emojis.
- Keep the 2-space indent already used in `install.sh`.

## Review Focus

- No `--release`: the array is empty and the script must still reach the build step.
- `--release`: the build call receives exactly one `--release` argument.
- `scripts/build.sh` and `scripts/release.sh` may expand a possibly empty array the same way.

---

### Task 1: Guard the empty-array expansion

**Files:**
- Modify: `scripts/install.sh:51`
- Inspect: `scripts/build.sh`, `scripts/release.sh`

**Interfaces:**
- Consumes: the `BUILD_ARGS` array declared at `scripts/install.sh:20`.
- Produces: no new names.

- [ ] **Step 1: Reproduce the failure pattern**

Run: `bash -c 'set -u; A=(); printf "[%s]\n" "${A[@]}"'`
Expected on bash 4.4 or later: prints `[]`, no error, so it does not reproduce here. Then run `bash -c 'set -u; A=(); echo ok ${A[@]+"${A[@]}"}'`. Expected: prints `ok`. Note in the commit message that the failure itself needs bash 3.2 and was not reproduced locally.

- [ ] **Step 2: Change the call at `scripts/install.sh:51`**

Replace `"${BUILD_ARGS[@]}"` with `${BUILD_ARGS[@]+"${BUILD_ARGS[@]}"}` so the line reads `./scripts/build.sh ${BUILD_ARGS[@]+"${BUILD_ARGS[@]}"}`. Add the one-line comment `# The guarded form keeps an empty array safe under set -u on bash older than 4.4.` above it.

- [ ] **Step 3: Check the other scripts for the same pattern**

Run: `grep -n '\[@\]' scripts/build.sh scripts/release.sh scripts/install.sh`
Expected: every expansion of an array that can be empty uses the guarded form. If `build.sh` or `release.sh` has an unguarded one, guard it the same way in this task. If none, change nothing.

- [ ] **Step 4: Verify the script**

Run: `bash -n scripts/install.sh && ./scripts/install.sh --help`
Expected: no parse error and the usage text prints.
Run: `shellcheck scripts/install.sh scripts/build.sh` if `shellcheck` is installed. Expected: no new warnings. If it is not installed, say so in the report.
Run: `bash -c 'BUILD_ARGS=(--release); echo ${BUILD_ARGS[@]+"${BUILD_ARGS[@]}"}'`
Expected: prints `--release`.

- [ ] **Step 5: Commit**

```bash
git add scripts/install.sh
git commit -m "fix(scripts): guard the empty build args in install.sh"
```
