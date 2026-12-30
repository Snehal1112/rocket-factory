# Risky Entries for API, Input and Risk-List Guards Implementation Plan

> **Spec:** docs/superpowers/specs/2026-12-30-risk-list-api-guards-design.md

> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A change to any of 12 guard files waits for the owner before it merges.

**Commit:** feat(risk): list the API and input guard files

**Architecture:** Add 12 exact paths to the repo override, drop the 9 `crates/` ones from `NOT_RISKY`, and pin all 12 with one test.

**Tech Stack:** Rust, TOML.

## Global Constraints

- One line per file in `risk_paths`, in alphabetical order. No folder globs.
- Comments are short full sentences.
- Cargo commands are per crate with `-j4`, never `--workspace` or `--all`.

## File Structure

| File | Change |
|---|---|
| `.factory/override.toml` | `risk_paths` gains 12 entries |
| `crates/factory-core/src/resolve.rs` | `NOT_RISKY` loses 9 entries, tests gain 1 |

## Review Focus

1. One of the 12 entries is removed later: the checks fail and name the path. Pinned by `the_repo_override_keeps_the_guard_files_risky`.
2. A path is listed as risky and left in `NOT_RISKY`: the checks fail. Pinned by `every_crate_file_is_classified`.
3. An entry is misspelled: the checks fail. Pinned by `the_repo_override_lists_only_real_paths`.
4. A dashboard entry, which the classification test never sees, is dropped: the checks fail. Pinned by `the_repo_override_keeps_the_guard_files_risky`.

---

### Task 1: List the 12 guard files as risky

**Files:**
- Modify: `.factory/override.toml`
- Modify: `crates/factory-core/src/resolve.rs` (`NOT_RISKY` and the `tests` module)

**Interfaces:**
- Consumes: the test helpers `repo_config() -> Config` and `is_risky(path: &str, config: &Config) -> bool` in `resolve.rs`.
- Produces: the test `the_repo_override_keeps_the_guard_files_risky`.

- [ ] **Step 1: Read the list and its tests**

Read `.factory/override.toml`, then `NOT_RISKY` and the tests that follow it in `crates/factory-core/src/resolve.rs`.

- [ ] **Step 2: Write the failing test**

Add it next to `the_repo_override_resolves`:

```rust
#[test]
fn the_repo_override_keeps_the_guard_files_risky() {
    // These files guard API access, untrusted input and this list.
    let config = repo_config();
    for path in [
        "crates/factory-supervisor/src/api/http.rs",
        "crates/factory-supervisor/src/api/mod.rs",
        "crates/factory-supervisor/src/spawn.rs",
        "dashboard/src/home_mode.rs",
        "dashboard/src/server.rs",
        "dashboard/src/main.rs",
        "crates/factory-engine/src/intake.rs",
        "crates/factory-engine/src/tracker.rs",
        "crates/factory-engine/src/notion/pick.rs",
        "crates/factory-engine/src/notion/source.rs",
        "crates/factory-git/src/tip.rs",
        "crates/factory-core/src/layout.rs",
    ] {
        assert!(is_risky(path, &config), "{path}");
    }
}
```

- [ ] **Step 3: Run it to verify it fails**

Run: `cargo test -j4 -p factory-core the_repo_override_keeps_the_guard_files_risky`
Expected: FAIL, the panic message is `crates/factory-supervisor/src/api/http.rs`.

- [ ] **Step 4: Add the 12 entries to `risk_paths` in `.factory/override.toml`**

The paths are the 12 in the test. Keep the array in alphabetical order, so the `dashboard/` entries sit between the `crates/` and `scripts/` ones.

- [ ] **Step 5: Remove the 9 `crates/` paths from `NOT_RISKY`**

The 3 `dashboard/` paths were never in it.

- [ ] **Step 6: Run the crate's tests**

Run: `cargo test -j4 -p factory-core`
Expected: PASS, including the new test, `every_crate_file_is_classified` and `the_repo_override_lists_only_real_paths`.

Next plan: none
