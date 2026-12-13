# Safe auto-merge 3: approving over failed checks

> **Spec:** docs/superpowers/specs/2026-12-13-safe-auto-merge-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A job that stopped on failed checks merges only with a reason, and the record keeps that reason.

**Commit:** feat(cli): ask for a reason to approve failed checks

**Architecture:** One rule on the board job decides every approve, for the CLI, the API and retry. The flag `--override` and the API field `override_reason` carry the reason. Sync failures get the real park kind so the rule sees them. The card is the next plan.

**Tech Stack:** Rust, clap, serde.

## Global Constraints

- Run cargo from the repo root with `-j4` and `-p <crate>`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")`.
- Code comments are short full sentences that end with a period. No emojis.
- Before finishing a task run `cargo fmt -p <crate>` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings` for each crate touched.
- New gate and request fields are optional. Old request files and old gate lines still parse.
- The merge keeps its own checks: the tip is the recorded head, `main` is clean, no scope violation.
- A reason is one line, not empty, with the same length limit as a waive reason.
- No `Cargo.toml` changes.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-core/src/board.rs` | the approve rule |
| `crates/factory-core/src/park.rs` | the next commands of a park |
| `crates/factory-core/src/gate_record.rs` | the optional `by` field |
| `crates/factory-engine/src/sync.rs`, `merge.rs`, `gate_record.rs`, `review.rs` | park kinds after a sync, approve lines |
| `crates/factory-cli/src/cli.rs`, `commands.rs` | the flag and the record text |
| `crates/factory-supervisor/src/request.rs`, `admit.rs`, `spawn.rs`, `api/write.rs` | the API field |

## Review Focus

1. A review asked for changes, then the fix broke the checks until the rounds ran out. The owner must still be able to merge with both reasons. Pinned by `override_and_waive_merge_after_a_real_fix_round`.
2. `main` moves after an override and the checks fail again. The job must park and ask again, not merge. Pinned by `an_override_does_not_cover_a_new_head`.
3. A double click sends a second approve. The second must be refused while the first is queued. Pinned by `a_second_override_request_is_refused`.
4. A reason with quotes reaches the command line. It must stay one argument. Pinned by `approve_args_carry_both_reasons`.
5. The gate record is off, as for Rocket. The rule must still hold. Pinned by `the_rule_holds_with_the_gate_record_off`.

---

### Task 1: The approve rule

**Files:**
- Modify: `crates/factory-core/src/board.rs`, `crates/factory-core/src/lib.rs`, `crates/factory-core/src/park.rs`
- Modify: every caller of `approve_refusal` in `factory-engine`, `factory-supervisor`, `factory-cli`, and its tests

**Interfaces:**
- Produces: `#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)] pub struct ApproveFlags { pub without_review: bool, pub waive: bool, pub override_checks: bool }`, exported from `factory-core`; `pub fn approve_refusal(&self, flags: ApproveFlags) -> Option<String>`; `ParkKind::next_for` with the same signature. The rule is pure domain logic, so it needs no port.

- [ ] **Step 1: Write the failing tests** in `board.rs`. Each job is in `needs-human` with the named park kind.

| Job | Flags | Result |
|---|---|---|
| `checks-failed`, no review yet | none, or `without_review` | `job 001 stopped on failed checks: use rework, or approve --override "<reason>" to merge anyway` |
| `checks-failed`, no review yet, or a review with no verdict | `override_checks` | `None` |
| `checks-failed`, open changes, roles pending | none | the same text with `approve --override "<reason>" --waive "<reason>"` |
| `checks-failed`, open changes, roles pending | `override_checks` | refused, contains `open review blockers` and `--waive` |
| `checks-failed`, open changes, roles pending | `override_checks` and `waive` | `None` |
| `checks-failed`, no open changes | `override_checks` and `waive` | `job 001 has no open review findings to waive` |
| `setup-failed` | each flag alone, and none | `job 001 stopped on a failed setup and has no work to merge: use factory retry 001, rework, or cancel` |
| `builder-tampered` | each flag alone, and none | `job 001 stopped because the builder changed a protected file, and that work was not committed: use rework, or cancel` |
| `risky-diff`, or stage `approve` | `override_checks` | `job 001 did not stop on failed checks, so there is nothing to override` |

Name them `failed_checks_need_an_override`, `an_override_needs_a_waiver_for_open_blockers`, `failed_setup_and_tampering_are_never_approved` and `an_override_needs_failed_checks`. The existing approve tests keep their results for every other park kind.

In `park.rs`, `next_for_checks_failed_lists_rework_then_the_override`: `ChecksFailed.next_for("012", ..)` gives `["factory rework 012 <note>", "factory approve 012 --override \"<reason>\""]`, and the second entry ends with ` --waive "<reason>"` when the verdict is `changes`.

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -j4 -p factory-core override`
Expected: FAIL, `cannot find struct 'ApproveFlags'`.

- [ ] **Step 3: Implement.** Order in `approve_refusal`: series waiting, failed setup, tampering, an override with nothing to override, failed checks, then the rules of today unchanged. The failed-checks branch returns for every flag set, so the older rules never see such a job. Update the callers with `ApproveFlags`; `retry.rs` passes the default.

- [ ] **Step 4: Run the tests**

Run: `cargo test -j4 -p factory-core`, `cargo test -j4 -p factory-engine`, `cargo test -j4 -p factory-supervisor`, `cargo test -j4 -p factory-cli`
Expected: PASS, 0 failed.

---

### Task 2: Failed checks after a sync keep their kind

**Files:**
- Modify: `crates/factory-engine/src/sync.rs`, `crates/factory-engine/src/merge.rs`, `crates/factory-engine/src/gate_record.rs` (`offers_approve`)
- Test: `crates/factory-engine/tests/gate_record.rs`, `crates/factory-engine/tests/sync_review.rs`, `crates/factory-engine/tests/park_evidence.rs`

**Interfaces:**
- Consumes: `SyncOutcome::Parked(String, Option<ParkKind>)`, `GateTarget::Key`, `ApproveFlags`.
- Produces: the two sync texts carry `Some(ParkKind::ChecksFailed)`. The checks run directly, as today; no new port is needed.

- [ ] **Step 1: Write the failing tests.**

| Test | Assertions |
|---|---|
| `checks_failing_after_a_requested_sync_write_checks_fail` (exists) | the outcome now holds `Some(ParkKind::ChecksFailed)`, and the job's `park_kind` is `checks-failed` |
| `checks_failing_after_an_automatic_sync_write_checks_fail` | the same through `merge_stage`: `park_kind` is `checks-failed`, one fail line under `checks`, none under `merge` |
| `an_override_does_not_cover_a_new_head` | an approved job, `main` moves, the check fails: `merge_stage` parks, and `approve_refusal` with default flags contains `--override` |
| `a_checks_failed_park_writes_no_approve_waiting` | no `approve` line with the result `waiting` |

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -j4 -p factory-engine --test gate_record after_a`
Expected: FAIL, the kind is `None` and the fail line is under `merge`.

- [ ] **Step 3: Implement.** In `merge.rs`, a sync park of kind `checks-failed` keeps that kind and writes under `GateKey::Checks`. Every other sync park stays as it is today. `offers_approve` is false for a command that holds `--override`.

- [ ] **Step 4: Run the tests**

Run: `cargo test -j4 -p factory-engine`
Expected: PASS, 0 failed.

---

### Task 3: The flag, the API field and the record

**Files:**
- Modify: `crates/factory-cli/src/cli.rs`, `crates/factory-cli/src/commands.rs`
- Modify: `crates/factory-supervisor/src/request.rs`, `admit.rs`, `spawn.rs`, `api/write.rs`
- Modify: `crates/factory-core/src/gate_record.rs`, `crates/factory-engine/src/gate_record.rs`, `review.rs`, `lib.rs`
- Modify: `docs/reference/software-factory.md`, `factory-admin-manual.md`, `factoryd-api.md`, `docs/guides/factory-user-guide.md`
- Test: `crates/factory-cli/tests/new_to_merged.rs`, `crates/factory-engine/tests/gate_record.rs`, the tests modules of the supervisor files

**Interfaces:**
- Consumes: `ApproveFlags`, `Job.reviewed_head`, `record_waiver`.
- Produces: the CLI flag `--override <REASON>` as the field `override_reason: Option<String>`, which conflicts with `--without-review`; `Request.override_reason: Option<String>` and `pub fn override_checks(self, reason: &str) -> Result<Request, RequestError>`; the API body field `override_reason`; `pub enum ApprovedBy { Auto, User }`, written as `auto` and `user`, in `GateLine.by: Option<ApprovedBy>`; `pub fn record_approve(driver: &Driver, job: &Job, result: GateResult, detail: &str, by: ApprovedBy)` in `factory-engine`. Agents and trackers keep their ports.

- [ ] **Step 1: Write the failing tests.**

| Test | Assertions |
|---|---|
| `approve_over_failed_checks_needs_the_override` (`new_to_merged.rs`) | a plain approve is refused with `--override`; `--override "flaky test"` merges; the ledger holds `approved by the user, checks failed: flaky test` |
| `override_and_waive_merge_after_a_real_fix_round` (`new_to_merged.rs`) | review CHANGES, then failing checks until the park: `--override a --waive b` merges, the ledger holds `approved by the user, checks failed, waived 1 blockers: a`, and `waivers.json` holds `b` |
| `override_and_without_review_conflict` (`cli.rs`) | clap refuses both flags together |
| `an_empty_or_long_override_reason_is_refused` (`new_to_merged.rs`) | empty, two lines and 201 characters are refused, 200 characters pass |
| `the_rule_holds_with_the_gate_record_off` (`new_to_merged.rs`) | `gate_record = false`: plain approve refused, override merges, no `gates.jsonl` |
| `an_override_writes_waived_and_skipped_review` (`gate_record.rs`) | `approve` is `waived` with `by` `user`; `review` is `skipped` with `last fix not reviewed` when an older head was reviewed, `not reviewed` when none was, and no such line when `reviewed_head` is the head |
| `an_auto_merge_is_marked_auto` (`gate_record.rs`) | the line is `approve pass "auto-merge"` with `by` `auto`; a `retried` line has no `by` |
| `old_gate_lines_parse_without_by` (core `gate_record.rs`) | a line without `by` parses, and a line with `by: None` does not write the key |
| `old_request_without_override_reason_parses`, `approve_args_carry_both_reasons` | the args are `--override=a "b"` and `--waive=c`, each as one argument |
| `override_reason_is_checked_by_the_api` (`api/write.rs`) | two lines give 400; with `without_review` gives 400; a plain approve of a `checks-failed` job gives 409 with `--override` |
| `a_second_override_request_is_refused` (`api/write.rs`) | the second call gives 409 while the first is queued |

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -j4 -p factory-cli --test new_to_merged override` and `cargo test -j4 -p factory-supervisor override`
Expected: FAIL, an unknown argument `--override` and a missing field.

- [ ] **Step 3: Implement.** `override` is a Rust keyword, so the field is `override_reason` with `#[arg(long = "override", value_name = "REASON")]`. Validate with `validate_one_line(reason, "override reason")`. Both reasons may come together. The `operator.approve` event gets `overridden = true` and the capped reason. A human approve of any kind is recorded through `record_approve` with `ApprovedBy::User`. The `review: skipped` line is written for every human approve whose head is not `reviewed_head`.

- [ ] **Step 4: Update the docs.** "Merge rules" gets the approve table of the spec's section 4 and the rule that an override covers one head. "Gate record" gets `by`, the new details and the sync park kind. The manual, the user guide and the API reference get the flag, the field, and the three refusals.

- [ ] **Step 5: Run the tests**

Run: `cargo test -j4 -p factory-core`, `cargo test -j4 -p factory-engine`, `cargo test -j4 -p factory-supervisor`, `cargo test -j4 -p factory-cli`
Expected: PASS, 0 failed.

Next plan: docs/superpowers/plans/2026-12-13-safe-auto-merge/plan-04-approve-card.md
