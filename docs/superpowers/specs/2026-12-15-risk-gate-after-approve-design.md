# Show the risk gate as waived once the user approved it

**Commit:** fix(dashboard): show approved risk gate as waived

## Goal

After a user approves a risky job, the dashboard shows its `risk` gate as `waived` instead of a red `fail`, and the merged card no longer says "1 failed".

## Overview

A job whose diff touches a risk path parks for the user. The driver writes `risk: fail` and `approve: waiting`. After `factory approve` it appends `approve: pass` and `merge: pass`. The file is append-only, so `risk: fail` stays in `gates.jsonl`.

The dashboard shows the last line of each gate for the round, so the risk mark stays red on a job that merged with the user's approval. Evidence from job 134: the round 2 lines are `risk fail`, `approve waiting`, `approve pass` ("approved by the user"), `merge pass`. 8 of 32 merged jobs with a gate record show the red mark (jobs 123, 127, 129, 130 and 132 to 135), and the failed gate is always `risk`. This is a display gap, not a blocker. Issue #174.

## Current state

| Part | Behaviour today | Where |
|---|---|---|
| Round gate state | `latest` takes the last line of the gate in the current round | `dashboard/src/gates.rs:147` |
| Stop gate | `stopped_at` is the last `fail` line of the round, whatever the gate | `dashboard/src/gates.rs:182` |
| Merged summary | the card counts `pass`, `fail`, `note` plus `waived`, `skipped` | `dashboard/static/board.js:811` |
| Waived mark | `waived` is a known state with its own mark style (`gm-waived`) | `dashboard/static/dashboard.css:402`, `board.js:783` |
| Who approved | the line has `by`: `user` for a person's approve, `auto` for the driver's; lines written before the field and the driver's `retried` line have none | `crates/factory-core/src/gate_record.rs:130-150`, `crates/factory-engine/src/merge.rs:589` |
| Approve lines | a person's approve writes `pass` ("approved by the user"), `waived` (over failed checks or with `--waive`) or `note` (`--without-review`, "approved without a review") | `crates/factory-cli/src/commands.rs:900-913` |

Gaps: nothing links a later `approve` to an earlier `risk: fail`, and a risk fail that the user already accepted still counts as the stop gate.

## Non-goals

- The driver writes no new line. `gates.jsonl` is unchanged, for old and new jobs.
- No other gate changes. A failed `checks` or `review` gate keeps its state after an approval.
- The ledger, the board and the `factory status` output stay as they are.

## Design

### Flow

```
lines of the round, in file order:
  risk fail  ->  approve waiting  ->  approve pass  ->  merge pass
                                          |
risk fail has a later approve pass/waived in the same round?
  yes -> state "waived", detail "risky, <approve detail>"
  no  -> state "fail" as today
```

### 1. A covered risk fail shows as waived

In `latest`, after the current line of the `risk` gate is chosen: when that line has result `fail` and the same round has a later `approve` line with result `pass`, `waived` or `note` that a person wrote (see the rule below), the gate gets state `waived`. The detail is `risky, ` followed by the detail of that approve line, for example `risky, approved by the user`. The round and the history text stay as they are.

"Later" means later in file order, which is the order of the `lines` slice. The first `approve` line after the risk fail that passed, was waived or was noted is the one used.

`RawLine` gets one optional field, `by: Option<String>` (`#[serde(default)]`), so the reader sees who approved. The JSON sent to the page does not change.

Helper signature, in `dashboard/src/gates.rs`:

```rust
/// The first `approve` line after `lines[at]`, in the same round, with result `pass`, `waived` or `note`, that a person wrote.
/// A person wrote it when `by` is `user`, or when `by` is missing and the detail starts with `approved by the user`.
/// `by: auto` and every other line without `by` (for example `retried`) never count.
fn approval_after(lines: &[RawLine], at: usize) -> Option<&RawLine>
```

Example: lines `risk fail r2`, `approve waiting r2`, `approve pass r2 "approved by the user"` give `risk` state `waived`, detail `risky, approved by the user`.

### 2. A risk fail after the approval stays a fail

If a sync brings new commits and the risk check fails again, the file reads `risk fail`, `approve pass`, `risk fail`, `approve waiting`. The last `risk` line has no later approve, so it stays `fail` and the job waits for a second approve. After that approve the last `risk` line is covered and shows `waived`.

### 3. The stop gate skips a covered risk fail

`stopped_at` is the last `fail` line of the round that is not a covered `risk` fail. When the only fail of the round is a covered risk fail, `stopped_at` is `None`.

### 4. Docs

The Gate record section of `docs/reference/software-factory.md` gets one sentence: the dashboard shows a `risk` fail that a later `approve` of the same round passed or waived as `waived`, with the detail `risky, <approve detail>`, and the file is not changed. `dashboard/README.md` gets the same note next to the `gates` field.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| `risk fail`, then `approve pass` in the same round | `risk` shows `waived` |
| `risk fail`, then `approve waived` with `by: user` (override or waive path) | `risk` shows `waived` |
| `risk fail`, then `approve pass` with `by: auto` (detail `auto-merge`) | stays `fail` |
| `risk fail`, then `approve pass` with no `by` and detail `retried` | stays `fail` |
| `risk fail`, then `approve pass` with no `by` and detail `approved by the user` (a line from before the field) | `risk` shows `waived` |
| `risk fail`, then `approve note` with `by: user` (`--without-review`) | `risk` shows `waived`, detail `risky, approved without a review` |
| `risk fail`, then `approve waiting` only | stays `fail` |
| `risk fail` in round 1, `approve pass` in round 2 | stays `fail`, the rounds differ (and the round 1 line is history only) |
| `approve pass` before the `risk fail` | stays `fail`, the approval is not later |
| `risk fail`, `approve pass`, `risk fail` | the last line is not covered, stays `fail` |
| Approve line cut by the 512 KiB tail | stays `fail`, nothing is guessed |
| A `risk` line with result `pass`, `note` or `skipped` | unchanged |
| A `fail` of any other gate (for example `checks`) | unchanged, even with a later approve |
| Job not merged yet, parked on a covered risk fail and a later `checks` fail | `stopped_at` is `checks` |
| Detail of the approve line is empty | the detail is `risky, ` without trailing text, trimmed to `risky` |

## Testing

In `dashboard/src/gates.rs` (unit tests, using `raw` and `job_at`; the detail needs a `RawLine` with a `detail` set):

- `a_risk_fail_before_an_approve_pass_shows_waived`
- `a_risk_fail_before_an_approve_waived_shows_waived`
- `a_risk_fail_before_an_approve_note_shows_waived`
- `an_auto_approve_does_not_waive_risk`
- `a_retried_approve_without_by_does_not_waive_risk`
- `an_old_approve_without_by_but_by_the_user_text_waives_risk`
- `a_waived_risk_gate_keeps_the_approve_text_in_its_detail`
- `a_risk_fail_with_only_approve_waiting_stays_fail`
- `an_approve_from_another_round_does_not_waive_risk`
- `an_approve_before_the_risk_fail_does_not_waive_it`
- `a_second_risk_fail_after_an_approval_stays_fail`
- `a_failed_checks_gate_stays_fail_after_an_approve`
- `stopped_at_skips_a_covered_risk_fail`
- `stopped_at_keeps_another_fail_next_to_a_covered_risk_fail`

In `dashboard/tests/board.test.js`: `a merged job with a waived risk gate counts a note, not a failure`, which builds a gate list with `risk` in state `waived` and checks that `gateSummary` has `1 note` and no `failed`.

Commands: `cargo test -j4 --manifest-path dashboard/Cargo.toml gates`, then `cargo test -j4 --manifest-path dashboard/Cargo.toml`, `node --test dashboard/tests` and `cargo fmt` plus `cargo clippy -j4 --manifest-path dashboard/Cargo.toml`.

## Files changed

- `dashboard/src/gates.rs`: `approval_after`, the `risk` rule in `latest`, the `stopped_at` rule and the tests.
- `dashboard/tests/board.test.js`: the merged summary test.
- `docs/reference/software-factory.md`, `dashboard/README.md`: the note in section 4.

## Constraints

- The server never writes `gates.jsonl`.
- The `GatesView` and `GateView` JSON shape stays the same, so no front end change is needed. `waived` is an existing state.
- Only the `risk` gate is rewritten. No other key is special-cased.
- The 18 gates, their order and the `history` text stay as they are.
- No new dependency. Cargo runs with `-j4`, and the front end uses Bun if a package step is needed.

## Acceptance criteria

- A job whose round has `risk fail` and then `approve pass` shows `risk` as `waived` with the detail `risky, approved by the user`.
- The same holds when the approve line is `waived` or `note` (an approve with `--without-review`), when it has `by: user`, and when it has no `by` and its detail starts with `approved by the user` (jobs 123 and 127).
- An approve with `by: auto`, or without `by` and with another detail such as `retried`, leaves `risk` as `fail`.
- `risk fail` with only `approve waiting` still shows `fail`.
- An approve from another round or from before the risk fail does not waive it.
- A risk fail that comes after the last approval stays `fail`.
- A failed gate other than `risk` stays `fail` after an approve.
- `stopped_at` ignores a covered risk fail and still reports any other fail of the round.
- A merged card with a waived risk gate shows `1 note` in its summary and no `failed` count.
- `gates.jsonl` is not changed, and the JSON shape of the gates view is the same.
- The two docs name the rule.

## Out of scope

- Writing a `risk: waived` line when the user approves (it would fix new jobs only).
- Waiving `checks`, `review` or `final-gate` after an approval.
- The second approve that a sync causes (#178).

## Decisions

- Where does the fix go? Options: the dashboard reader, a `risk: waived` line written by the driver at approve, both. Chosen: the dashboard reader. Decided by: user
- Which failed gates does an approval turn into `waived`? Options: `risk` only, any earlier fail of the round, `risk` and `final-gate`. Chosen: `risk` only. Decided by: user
- What does an approval cover when the job parks a second time? Options: only a risk fail that comes before it, any approve in the round covers every risk line. Chosen: only a risk fail that comes before it. Decided by: user
- Does `stopped_at` skip a covered risk fail? Options: skip it, keep it. Chosen: skip it, so a merged or re-parked job does not report a stop that the user already cleared. Decided by: call
- What is the detail of the waived gate? Options: `risky, <approve detail>`, the approve detail alone, a fixed text. Chosen: `risky, <approve detail>`, so the text follows the approve line (plain or override). Decided by: call
- Which approve lines count? Options: only `by: user`; `by: user` plus an old line with no `by` whose detail starts with `approved by the user`; any approve line. Chosen: the second, so the 8 old cards are fixed and no driver-written approve (`by: auto`, `retried`) can hide a risk. The result must be `pass`, `waived` or `note`, because a person's approve is written as `waived` over failed checks and as `note` with `--without-review`. Decided by: user
