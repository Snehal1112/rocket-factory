# Name the real trigger of a risky park

## Goal

A risky park lists only the files that keep the diff risky, and says whether the Cargo files were cleared.

## Overview

The Cargo lock check can clear `Cargo.toml` and `Cargo.lock` changes that bring in no outside code. It runs only when every risky path is a Cargo file. In a mixed diff it is skipped silently, and the park lists the Cargo files beside the real trigger, so the owner cannot tell whether they matter.

The fix is to run the check on the Cargo files of a mixed diff too. The job still parks. Only the list and the message change.

## Current state

| Part | Today |
|---|---|
| `Engine::risk_in` (`crates/factory-engine/src/cargo_risk.rs`) | Returns all risky paths with no note unless every one is `cargo_clearable` |
| Park reason (`review.rs`, `risky_summary`) | `risk_summary(&risk.risky, ..)`, never the note |
| Gate line (`review.rs`, `risk_line`) | A risky diff drops the note |
| `risky-paths.txt` (`review.rs`) | Holds `risk.risky` from the first risky review. This job changes its content to every changed path that matches `risk_paths` |
| Park card (`park.rs`, `risk_part`) | Already appends the note when there is one |
| `outside_note` (`cargo_risk.rs`) | Lists every outside crate, 45 names in job 123, on one line |

## Non-goals

- No change to which diffs park. A mixed diff stays risky.
- No change to the reviewer model, the fix rounds or the carried approval.
- No change to `risk_paths` or `.factory/override.toml`.

## Design

```
risky paths -> split into clearable Cargo files and the rest
  no clearable file, or cargo_lock_check = false -> as today, no note, no cargo run
  only clearable files                           -> as today (normal on pass)
  both, check passes                             -> risky, list = the rest, pass note
  both, check fails or cannot run                -> risky, list = all, failure note
```

### 1. The verdict in `risk_in`

The gate `risky.iter().all(cargo_clearable)` becomes "at least one risky path is `cargo_clearable`". The out-of-scope test, the memo, `cargo-check.txt` and the one ledger line per real run stay as they are, for mixed diffs too. The stored `same` still means "the Cargo files are clear". Turning it into a `Risk` depends on the paths:

- `same` and no other risky path: `Normal`, empty list.
- `same` and other risky paths: `Risky`, list without the clearable files.
- not `same`: `Risky`, the whole list.

`Risk` keeps its shape: `class`, `risky`, `note`.

### 2. The park reason and the gate line

When a risky diff has a note, the reason and the gate detail end with `; <short note>`, where the short note is described in section 3.

```
risky diff: risky paths (1): crates/factory-core/src/resolve.rs; cargo lock check: no outside code changed, Cargo files are not risky
```

`risk_line` keeps its signature, and its third argument is renamed from `cleared_by_lock` to `note`. A risky result is `risky: <paths>` plus `; <short note>` when there is one. The pass cases are unchanged. The doc comment that says the note is ignored for a risky diff, and the assertion of `risk_line_cleared_by_lock_says_so` that pins it, are updated. A small function in `review.rs`, `risk_reason(risky: &[String], note: Option<&str>, cfg: &Config) -> String`, builds `risky_summary` so it can be tested.

`risk_part` needs no change: its list shrinks with `Risk::risky` and it already appends the full note.

`risky-paths.txt` is different. It records every changed path that matches `risk_paths`, before any clearing. `risk_part` compares against it to name the paths that fix rounds added, so a Cargo file that was in the first diff, cleared then and risky later, is not reported as added.

### 3. Short crate lists on the one-line texts only

The ledger, `cargo-check.txt` and the park card keep every crate name, because the owner reads them before approving outside code. Only the park reason and the gate line are shortened. A function in `review.rs`, `short_note(note: &str) -> String`, acts on a note that starts with `cargo lock check: outside crates added: ` and returns every other note unchanged. It shows at most 5 names in each of the three lists, then ` (+N more)`.

```
cargo lock check: outside crates added: a 1, b 1, c 1, d 1, e 1 (+2 more); removed: none; source or checksum changed: none, diff stays risky
```

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| Mixed diff, a temp folder or export failure | All paths stay listed, the failure note shows, nothing is stored |
| Mixed diff, a lock gains an outside crate | All paths stay listed with the outside note |
| Mixed diff, a changed path outside the project | All paths stay listed with that note |
| A Cargo file that another glob also matches | Not clearable, stays listed even on a pass |
| Fix rounds change the head | The check runs again for the new head |
| A lock that does not match its manifest | Cargo fails, all paths stay listed |

## Testing

In `cargo_risk.rs`, with the existing `engine_with_job`, `passing_job`, `outside_job` and `config` fixtures. A mixed job adds the file `a/src/guard.rs` to the job commit and the glob `a/src/guard.rs` to `config().risk_paths`.

| Test | Assertions |
|---|---|
| `a_mixed_diff_drops_cleared_cargo_files` | class is `Risky`, `risky == ["a/src/guard.rs"]`, note is `PASS_NOTE` |
| `a_mixed_diff_keeps_uncleared_cargo_files` | the outside crate case keeps the Cargo paths and `a/src/guard.rs`, note holds `outside crates added` |
| `a_mixed_diff_with_the_check_off_has_no_note` | `cargo_lock_check = false`: all paths, `note` is `None` |

In `review.rs`: `the_short_note_caps_long_lists` (7 added names give 5 names and `(+2 more)`, exactly 5 give no `more`, any other note is returned unchanged), `risky_before_clearing_keeps_cargo_files`, `a_risky_line_carries_the_note` asserts `risk_line(true, ["a.rs"], Some("n"))` is `(Note, "risky: a.rs; n")`, and `the_reason_carries_the_note` asserts `risk_reason` ends with `; n` with a note and has no `;` without one.

Commands: `cargo test -j4 -p factory-engine cargo_risk`, `cargo test -j4 -p factory-engine review`, `cargo clippy -j4 -p factory-engine --all-targets -- -D warnings`.

## Files changed

- `crates/factory-engine/src/cargo_risk.rs`
- `crates/factory-engine/src/review.rs`
- `docs/reference/software-factory.md` (the Cargo lock check section)

## Constraints

- No unwrap in production Rust, no git CLI.
- The check must still only ever make a diff less risky for Cargo files. It never clears a path that is not `cargo_clearable`.
- `cargo_risk.rs` and `review.rs` are on the risky list, so this job parks for approval.

## Acceptance criteria

- A mixed diff whose Cargo check passes parks with only the other paths listed and the pass note in the reason.
- A mixed diff whose Cargo check fails or cannot run parks with all paths listed and the failure note.
- A mixed diff with `cargo_lock_check = false` parks as today.
- A Cargo-only diff behaves as today.
- The `risk` gate line of a risky diff carries the note.
- The park reason and the gate line show at most 5 names per crate list; the ledger, `cargo-check.txt` and the park card show every name.
- A Cargo file that was in the first risky diff is never reported as added by fix rounds.
- The reference doc says the check also runs on mixed diffs and what it then changes.

## Out of scope

Keeping an approval across re-parks and shortening the risky list each get their own spec.

## Decisions

- What should the park message do in a mixed diff? Options: run the check and report it, only say it was skipped, list triggers and Cargo files separately. Chosen: run the check and report it. Decided by: user
- Where does the result show? Options: the park reason, gate line and Risk part; only the Risk part; the reason and Risk part without the gate line. Chosen: all three. Decided by: user
- Where is the crate list cut? Options: only the park reason and gate line, nowhere, everywhere at 5 names. Chosen: only the park reason and gate line, at 5 names; the ledger and the card keep every name. Decided by: user
