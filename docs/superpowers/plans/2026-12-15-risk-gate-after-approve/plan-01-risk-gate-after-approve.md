# Risk Gate After Approve Implementation Plan

> **Spec:** docs/superpowers/specs/2026-12-15-risk-gate-after-approve-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** The dashboard shows a `risk` gate that a later approve covered as `waived`, so an approved job no longer shows a red risk mark.

**Commit:** fix(dashboard): show approved risk gate as waived

**Architecture:** `latest` in `dashboard/src/gates.rs` already picks the last line of each gate in the round. It gets one rule for the `risk` gate and one for `stopped_at`, both built on a helper that finds a covering `approve` line. `gates.jsonl`, the driver and the JSON shape stay as they are.

**Tech Stack:** Rust (the `dashboard/` workspace, its own `Cargo.toml`), node test runner for `dashboard/tests`.

## Global Constraints

- The server never writes `gates.jsonl`. The `GatesView` and `GateView` shape stays the same.
- Only the `risk` gate is rewritten. Other failed gates keep their state.
- Cargo runs with `-j4`. The dashboard is its own workspace, so use `--manifest-path dashboard/Cargo.toml`, never `--workspace` or `--all`.
- Tests use `.expect("...")`, never the unwrap call.

## Review Focus

1. A `risk: fail` with an `approve: waiting` only. The user expects the mark to stay red while the job waits. Pinned by `a_risk_fail_with_only_approve_waiting_stays_fail`.
2. A second park after a sync (`risk fail`, `approve pass`, `risk fail`). The user expects red until the second approve. Pinned by `a_second_risk_fail_after_an_approval_stays_fail`.
3. An approve of another round. Pinned by `an_approve_from_another_round_does_not_waive_risk`.
4. An approve line with an empty detail. The detail reads `risky`, with no trailing comma. Pinned by `an_empty_approve_detail_gives_a_plain_risky_detail`.
5. A covered risk fail next to a real fail in the same round. `stopped_at` names the real one. Pinned by `stopped_at_keeps_another_fail_next_to_a_covered_risk_fail`.

## File Structure

- `dashboard/src/gates.rs`: `approval_after`, the `risk` rule in `latest`, the `stopped_at` rule, and the unit tests.
- `dashboard/tests/board.test.js`: the merged summary test.
- `docs/reference/software-factory.md`, `dashboard/README.md`: one note each.

### Task 1: Waive a covered risk fail in the gates reader

**Files:**
- Modify: `dashboard/src/gates.rs`

**Interfaces:**
- Consumes: `RawLine` (which gets a new field `pub by: Option<String>` with `#[serde(default)]`; `raw` and the test helpers set it to `None`), `latest(lines: &[RawLine], job: &Job) -> GatesView`, the test helpers `raw(gate, result, round)`, `job_at(stage, round)` and `state_of(view, gate)` in the same file.
- Produces: `fn approval_after(lines: &[RawLine], at: usize) -> Option<&RawLine>`, the first `approve` line after `lines[at]` with the same round and result `pass`, `waived` or `note` that a person wrote: `by` is `user`, or `by` is missing and the detail starts with `approved by the user`. `by: auto` and any other line without `by` never count. `latest` returns `risk` with state `waived` and detail `risky, <approve detail>` (`risky` when that detail is empty) when the current `risk` line is a `fail` with such an approve. `stopped_at` skips a covered `risk` fail.

- [ ] **Step 1: Read the code.** Read `dashboard/src/gates.rs` (`latest`, `is_stale`, the test helpers) and the Gate record section of `docs/reference/software-factory.md`.

- [ ] **Step 2: Write the failing tests** in the `tests` module of `dashboard/src/gates.rs`. Add a helper `fn with_detail(mut line: RawLine, detail: &str) -> RawLine` that sets `line.detail`. Add `fn with_by(mut line: RawLine, by: &str) -> RawLine` that sets `line.by`. One full example:

```rust
#[test]
fn a_risk_fail_before_an_approve_pass_shows_waived() {
    let lines = vec![
        raw("risk", "fail", 2),
        raw("approve", "waiting", 2),
        with_by(with_detail(raw("approve", "pass", 2), "approved by the user"), "user"),
    ];
    let view = latest(&lines, &job_at("merged", 2));
    let risk = view.list.iter().find(|g| g.gate == "risk").expect("row");
    assert_eq!(risk.state, "waived");
    assert_eq!(risk.detail, "risky, approved by the user");
    assert_eq!(risk.round, 2);
}
```

Every covering approve line in the table below is built with `with_by(.., "user")`, except the three rows that name another `by`. The others, each with `job_at("merged", 2)` unless noted and `state_of` on `risk`:

| Test | Lines (gate result round) | Expected |
|---|---|---|
| `a_risk_fail_before_an_approve_waived_shows_waived` | risk fail 2, approve waived 2 | `waived` |
| `a_risk_fail_before_an_approve_note_shows_waived` | risk fail 2, approve note 2 detail `approved without a review` | `waived`, detail `risky, approved without a review` |
| `an_auto_approve_does_not_waive_risk` | risk fail 2, approve pass 2 with `by` `auto`, detail `auto-merge` | `fail` |
| `a_retried_approve_without_by_does_not_waive_risk` | risk fail 2, approve pass 2 detail `retried`, no `by` | `fail` |
| `an_old_approve_without_by_but_by_the_user_text_waives_risk` | risk fail 2, approve pass 2 detail `approved by the user`, no `by` | `waived` |
| `a_waived_risk_gate_keeps_the_approve_text_in_its_detail` | risk fail 2, approve pass 2 `by` `user`, detail `approved by the user, checks failed: x` | detail `risky, approved by the user, checks failed: x` |
| `an_empty_approve_detail_gives_a_plain_risky_detail` | risk fail 2, approve pass 2 (no detail) | detail `risky` |
| `a_risk_fail_with_only_approve_waiting_stays_fail` | risk fail 2, approve waiting 2 (job `needs-human`) | `fail` |
| `an_approve_from_another_round_does_not_waive_risk` | risk fail 2, approve pass 1 | `fail` |
| `an_approve_before_the_risk_fail_does_not_waive_it` | approve pass 2, risk fail 2 | `fail` |
| `a_second_risk_fail_after_an_approval_stays_fail` | risk fail 2, approve pass 2, risk fail 2, approve waiting 2 (job `needs-human`) | `fail` |
| `a_failed_checks_gate_stays_fail_after_an_approve` | checks fail 2, approve pass 2, checked on `checks` | `fail` |
| `stopped_at_skips_a_covered_risk_fail` | risk fail 2, approve pass 2 | `stopped_at` is `None` |
| `stopped_at_keeps_another_fail_next_to_a_covered_risk_fail` | risk fail 2, checks fail 2, approve pass 2 (job `needs-human`) | `stopped_at` is `Some("checks")` |

- [ ] **Step 3: Run the tests and expect them to fail.** Run `cargo test -j4 --manifest-path dashboard/Cargo.toml gates`. Expected: the new tests fail with assertions such as `left: "fail", right: "waived"`; the helper `with_detail` compiles.

- [ ] **Step 4: Implement** `approval_after` and the two rules in `dashboard/src/gates.rs`. `latest` needs the index of the current `risk` line, so look it up with `rposition` over `lines` for the gate and round. Keep the stale check first. The detail is `risky, <approve detail>` or `risky` when the approve detail is empty. For `stopped_at`, scan `lines` by index and skip a `risk` fail whose index has an `approval_after`.

- [ ] **Step 5: Run the tests and expect them to pass.** Run `cargo test -j4 --manifest-path dashboard/Cargo.toml gates`. Expected: all gates tests pass, including the 14 new ones and the existing `stopped_at_is_the_last_fail_of_the_round`. Then run `cargo test -j4 --manifest-path dashboard/Cargo.toml` (whole dashboard crate), `cargo fmt --manifest-path dashboard/Cargo.toml -- --check` and `cargo clippy -j4 --manifest-path dashboard/Cargo.toml -- -D warnings`.

### Task 2: Merged summary test and the docs

**Files:**
- Modify: `dashboard/tests/board.test.js`, `docs/reference/software-factory.md`, `dashboard/README.md`

**Interfaces:**
- Consumes: `board.gateSummary(job)`, `makeJob`, `gatesOf(states, stoppedAt)` in `dashboard/tests/board.test.js` (see the existing summary test next to `"14 passed · 1 note · 3 skipped"`).
- Produces: nothing new in code. The front end already treats `waived` as a note.

- [ ] **Step 1: Read.** Read the gate summary tests in `dashboard/tests/board.test.js` and `gateSummary` in `dashboard/static/board.js`.

- [ ] **Step 2: Write the test** `a merged job with a waived risk gate counts a note, not a failure` in `dashboard/tests/board.test.js`:

```js
test("a merged job with a waived risk gate counts a note, not a failure", () => {
  const states = { builder: "pass", checks: "pass", review: "pass", risk: "waived", merge: "pass", approve: "pass" };
  const summary = board.gateSummary(makeJob({ stage: "merged", gates: gatesOf(states) }));
  assert.equal(summary, "5 passed · 1 note");
  assert.doesNotMatch(summary, /failed/);
});
```

- [ ] **Step 3: Run it.** Run `node --test dashboard/tests/board.test.js`. Expected: pass on unchanged front end code (this pins the rule that `waived` counts as a note, which the reader change relies on).

- [ ] **Step 4: Update the docs.** In the Gate record section of `docs/reference/software-factory.md`, add one sentence: the dashboard shows a `risk` fail that a later `approve` line of the same round passed or waived as `waived`, with the detail `risky, <approve detail>`, and the file is not changed; a `risk` fail after the last approve stays `fail`. Add the same note next to the `gates` field description in `dashboard/README.md`.

- [ ] **Step 5: Run the checks.** Run `node --test dashboard/tests` (expected: all pass) and `cargo test -j4 --manifest-path dashboard/Cargo.toml` (expected: all pass).

Next plan: none
