# Keep API, input and risk-list guards on the risky list

## Goal

A change to a file that guards API access, untrusted input or the risk list itself waits for the owner before it merges.

## Overview

The risky list in `.factory/override.toml` names the files whose edits can weaken a gate. An audit of every unlisted file found 61 that can also weaken a guard, 22 of them high. Listing all 61 would park far more jobs: on the 81 code commits since 2026-12-13, commits touching a risky file would rise from 45 (56%) to 67 (83%).

The owner chose a narrow set of 12 high files, which raises that figure to 54 (67%). The figures come from git history, including commits no factory job made, so they are estimates. The audit reports are model output; nobody tried the bad edits.

## Current state

The rust preset's `risk_paths` and `.factory/**` apply first, and `.factory/override.toml` on the base-branch tip adds to them. None of these 12 files matches today. The 9 under `crates/` are named in `NOT_RISKY` (`crates/factory-core/src/resolve.rs:937`).

| File | What it guards |
|---|---|
| `crates/factory-supervisor/src/api/http.rs` | loopback Host check (`:42`) and bearer token (`:54`) |
| `crates/factory-supervisor/src/api/mod.rs` | runs the Host and token checks before a request body is read (`:148`) |
| `crates/factory-supervisor/src/spawn.rs` | builds the `factory` arguments, including approve flags (`:100`) |
| `dashboard/src/home_mode.rs` | holds the API token server-side (`:98`) |
| `dashboard/src/server.rs` | allows only local Host headers (`:291`) |
| `dashboard/src/main.rs` | binds the dashboard to `127.0.0.1` (`:32`) |
| `crates/factory-engine/src/intake.rs` | decides which issue may be picked up (`:282`) |
| `crates/factory-engine/src/tracker.rs` | reads who labelled an issue and when it was edited (`:425`, `:464`) |
| `crates/factory-engine/src/notion/pick.rs` | decides whether a card editor is trusted (`:88`) |
| `crates/factory-engine/src/notion/source.rs` | skips a ready card whose last editor is not trusted (`:247`) |
| `crates/factory-git/src/tip.rs` | reads files from the base tip, the override file among them (`:10`) |
| `crates/factory-core/src/layout.rs` | names the override file the driver reads (`:7`) |

The gap: a job can change any of these and merge on AI review alone. The 3 dashboard files are outside the classification test, which walks `crates/` only, so nothing flags them.

## Non-goals

- Adding the other 49 files the audit named.
- Changing how a risky diff parks, or what carried approval does.
- Moving `NOT_RISKY` out of `resolve.rs`.
- Covering new dashboard files automatically.

## Design

```
.factory/override.toml   risk_paths gains 12 exact paths
resolve.rs               NOT_RISKY loses the 9 crates paths
resolve.rs tests         one new test names all 12
```

### 1. The list

Add the 12 paths in the table to `risk_paths`, one line per file, kept in alphabetical order. No folder globs.

### 2. NOT_RISKY

Remove the 9 `crates/` paths. `every_crate_file_is_classified` fails when a path is both risky and in `NOT_RISKY`, so steps 1 and 2 land together.

### 3. The pinning test

Add `the_repo_override_keeps_the_guard_files_risky` to the tests in `resolve.rs`. It builds the repo's own settings with `repo_config()` and asserts `is_risky(path, &config)` for each of the 12 paths, with the path as the failure message.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| A job edits one of the 12 files and is approved by review | It parks as `risky diff` and waits for the owner. |
| One of the 12 is removed from the list | The new test fails and names the path. The job also parks, because the list and the test are risky files. |
| One of the 12 is renamed | `the_repo_override_lists_only_real_paths` fails until the list is updated; the new test fails until it names the new path. |
| A new file in `dashboard/src/` | Not risky. |
| A job waits for approval when this change merges | Its approval is not carried over a moved base, because `.factory/override.toml` changed. It may need a second approve. |
| This change's own job | It parks, because it edits `.factory/override.toml` and `resolve.rs`. |

## Testing

- `factory-core`: `the_repo_override_keeps_the_guard_files_risky` (new). It fails before the list changes, naming the first path it checks.
- `factory-core`: `every_crate_file_is_classified` and `the_repo_override_lists_only_real_paths` pass unchanged.
- Command: `cargo test -j4 -p factory-core`.

## Files changed

- `.factory/override.toml`
- `crates/factory-core/src/resolve.rs`

## Constraints

- The list may only add to the project's settings.
- Comments are short full sentences.

## Acceptance criteria

- Each of the 12 paths counts as risky under the repo's settings.
- None of the 9 `crates/` paths is in `NOT_RISKY`.
- A test names all 12 paths and fails when one is not risky.
- `cargo test -j4 -p factory-core` passes.

## Out of scope

The 39 medium files from the audit stay unlisted: among them the supervisor's scheduler and daily budget, the CLI's `cli.rs` and `project.rs`, the dashboard's `changes.rs` and `model.rs`, and the frontend's build and action files.

## Follow-ups

- Decide whether to list the other 10 high files from the risk audit: `factory-engine` `compat.rs`, `ports.rs`, `recover.rs`, `codex_prep.rs` and `kb.rs`, `factory-agent` `child.rs` and `codex.rs`, `dashboardv1/package.json`, `dashboardv1/src/lib/actions.ts` and `dashboard/static/projects.js`.

## Decisions

- Which unlisted files should the audit cover? Options: every unlisted file with the dashboard, only the crates. Chosen: every unlisted file, dashboard included. Decided by: user
- Which files should join the risky list? Options: all 61, the 22 high ones, a narrow 12. Chosen: the narrow 12. Decided by: user
- How should the 12 files be listed? Options: one line per file, whole folders, files plus `dashboard/src/**`. Chosen: one line per file. Decided by: user
- What happens to the files left out? Options: one follow-up for the 10 high ones, no ticket, two tickets. Chosen: one follow-up for the 10 high ones. Decided by: user
- Should a test pin the 12 files? Options: one test for all 12, no test, a test for the dashboard files only. Chosen: one test for all 12. Decided by: user
