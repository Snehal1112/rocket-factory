# Second Approve After Sync Implementation Plan

> **Spec:** docs/superpowers/specs/2026-12-18-second-approve-after-sync-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A user's approval of a risky job survives a sync when the job's change is identical, so the same `factory approve` run merges.

**Commit:** feat(merge): carry an approval over a clean sync

**Architecture:** `factory_git::Repo::same_change` proves the change is the same (paths and file bytes). `merge_stage_approved` passes an in-memory `Approval` into the merge loop and `sync_with`, which treats a `RiskyDiff` decision as `AutoMerge` when the proof and the unchanged risk rules hold. The CLI passes the approval and prints one line. Nothing is stored on disk.

**Tech Stack:** Rust, git2 behind `factory_git::Repo` (concrete, no port; the engine calls it directly), the existing test fixtures.

## Global Constraints

- Default-deny: any doubt or git error means no carry-over, and the job parks as today.
- Git stays behind `factory_git::Repo`. Never shell out to git.
- The approval is never written to disk. The new `merge.approval_carried` event is optional output; no board, ledger or event field becomes required.
- Cargo runs with `-j4` per crate, never `--workspace` or `--all`.
- Tests use `.expect("...")` and `expect_err`, never the unwrap call.
- No file in `crates/` outside `tests/` is added.

## Review Focus

1. A touched file changed on the base while another file only shifted. The user expects a park. Pinned by `a_changed_touched_file_after_sync_parks_again`.
2. The risk rules file changed between the bases. The user expects a park. Pinned by `a_changed_override_file_after_sync_parks_again`.
3. A caller without an approval (`retry`, `run`). The user expects today's park. Pinned by `a_call_without_an_approval_parks_after_sync`.
4. The final gate failing after a carry-over. The user expects a park and no merge. Pinned by `a_carry_over_runs_the_final_gate`.
5. A deleted file in the job's change. It counts as absent in both heads. Pinned by `same_change_counts_a_deleted_file_as_absent_in_both`.

## File Structure

- `crates/factory-git/src/repo.rs`: `Repo::same_change` and its tests (in the `tests` module there).
- `crates/factory-engine/src/merge.rs`: `Approval`, `ApprovedMerge`, `merge_stage_approved`, the approval threaded through `try_merge`.
- `crates/factory-engine/src/sync.rs`: the carry-over in `sync_with` and the records.
- `crates/factory-engine/src/lib.rs`: re-export `Approval`, `ApprovedMerge`, `merge_stage_approved`.
- `crates/factory-engine/tests/merge.rs`: the engine tests.
- `crates/factory-cli/src/commands.rs`: pass the approval and print the line.
- `crates/factory-cli/tests/new_to_merged.rs`, `operator_events.rs`: the CLI tests.
- `docs/reference/software-factory.md`: one paragraph.

### Task 1: Prove a change is the same

**Files:**
- Modify: `crates/factory-git/src/repo.rs`

**Interfaces:**
- Consumes: `Repo::changed_paths(base, head) -> Result<Vec<String>>` (`repo.rs:349`), `Repo::file_at(commit, rel) -> Result<Option<String>>` (`tip.rs:42`), and the repo helpers the existing tests in `repo.rs` use to commit files.
- Produces: `pub fn same_change(&self, old_base: &str, old_head: &str, new_base: &str, new_head: &str) -> Result<bool>`. True only when the two `changed_paths` sets are equal and, for every path, the file bytes at `old_head` and `new_head` are equal or absent in both. Any git error is returned as `Err`, and callers treat `Err` as false.

- [ ] **Step 1: Read.** Read `changed_paths`, `file_at` and the tests module of `crates/factory-git/src/repo.rs`.

- [ ] **Step 2: Write the failing tests** in the tests module. Build each case as the existing tests build a repo with a base commit, a job commit and a later base commit. One full example:

```rust
#[test]
fn same_change_is_true_when_paths_and_bytes_match() {
    // base B1 has a.txt; the job head H1 adds docs/x.md; main moves to B2 by adding other.txt;
    // the synced head H2 is H1 plus B2, so docs/x.md has the same bytes in H1 and H2.
    let t = repo_with_synced_job("docs/x.md", "job\n", "other.txt");
    assert!(t.repo.same_change(&t.b1, &t.h1, &t.b2, &t.h2).expect("same"));
}
```

The others, built the same way:

| Test | Setup | Expected |
|---|---|---|
| `same_change_is_false_when_a_touched_file_changed_on_the_base` | main also edits `docs/x.md`, H2 holds the merged text | `false` |
| `same_change_is_false_when_the_path_sets_differ` | H2 adds one more changed path | `false` |
| `same_change_ignores_a_base_edit_in_an_untouched_file` | main edits only `other.txt` | `true` |
| `same_change_counts_a_deleted_file_as_absent_in_both` | the job deletes `a.txt`, both heads lack it | `true` |
| `same_change_is_an_error_for_an_unknown_commit` | `old_head` is `"deadbeef"` | `Err` |

- [ ] **Step 3: Run the tests and expect them to fail.** Run `cargo test -j4 -p factory-git same_change`. Expected: `no method named 'same_change' found for struct 'Repo'`.

- [ ] **Step 4: Implement `same_change`** next to `changed_paths`: sort and compare the two path sets, then compare `file_at` for each path.

- [ ] **Step 5: Run the tests and expect them to pass.** Run `cargo test -j4 -p factory-git`. Expected: all pass, including the 6 new ones.

### Task 2: Carry the approval over a sync in the engine

**Files:**
- Modify: `crates/factory-engine/src/merge.rs`, `crates/factory-engine/src/sync.rs`, `crates/factory-engine/src/lib.rs`
- Test: `crates/factory-engine/tests/merge.rs`

**Interfaces:**
- Consumes: `Repo::same_change` (added by the same-change task), `Repo::file_at`, `Layout`'s `FACTORY_OVERRIDE_REL_FILE` (`.factory/override.toml`), `record_approve(driver, job, result, detail, by)` and `ApprovedBy::User`, `driver.ledger(&job).ruling(text)`, `merge_stage`, `try_merge`, `sync_with`, `Decision`, `ParkKind::RiskyDiff`, and the fixtures `common::approved_job_config(runner, config)`, `common::commit_file`, `common::worktree_of`, `common::record_head`.
- Produces:
  - `pub struct Approval { pub head: String, pub base: String }`.
  - `pub struct ApprovedMerge { pub result: MergeResult, pub carried: Option<usize> }`.
  - `pub fn merge_stage_approved(driver: &Driver, id: &str, approval: Option<Approval>) -> Result<ApprovedMerge, EngineError>`. `merge_stage` calls it with `None` and returns `.result`.
  - In `sync_with`, an approval that is present, a `NeedsHuman { kind: RiskyDiff }` decision, `same_change(approval.base, approval.head, new_base, new_head)` true (an `Err` counts as false) and an unchanged `.factory/override.toml` (equal `file_at` at `approval.base` and at the new base tip) take a dedicated path, `Engine::carry_approval(files: usize) -> Result<StageOutcome, EngineError>` (in `sync.rs` or `park.rs` next to `park_after_sync`), not the `AutoMerge` path. It runs `final_gate()`, moves the job to the approve stage, and writes only the records below; it writes no `auto-merge` ruling and no `by: auto` gate line. The carry-over writes the ledger ruling `approval carried over after sync: same <n> files, same contents`, an `approve` gate line (`pass`, `by: user`, the same text) through `record_approve`, and logs `merge.approval_carried` with `job` and `files`. Every other decision is untouched.

- [ ] **Step 1: Read.** Read `merge_stage`, `try_merge` and the sync loop in `merge.rs`, `sync_with` and its `Decision` match in `sync.rs`, `apply_decision` in `review.rs`, and the existing sync tests in `crates/factory-engine/tests/merge.rs` (`main_moved_triggers_a_sync_then_merges`, `a_sync_conflict_parks`).

- [ ] **Step 2: Write the failing tests** in `crates/factory-engine/tests/merge.rs`. Use a config whose `risk_paths` is `["docs/**"]` (the fixture job adds `docs/hello.txt`), so the sync review decides `RiskyDiff`, and move main with `common::commit_file(&fx.main, "other.md", "o")`. One full example:

```rust
#[test]
fn an_approved_risky_job_merges_after_a_clean_sync() {
    let cfg = factory_core::Config { risk_paths: vec!["docs/**".into()], ..Default::default() };
    let fx = common::approved_job_config(common::approving_runner(6), cfg);
    common::commit_file(&fx.main, "other.md", "o");
    let approval = factory_engine::Approval {
        head: fx.head.clone(),
        base: fx.driver.job(&fx.id).expect("job").base.expect("base"),
    };
    let out = factory_engine::merge_stage_approved(&fx.driver, &fx.id, Some(approval)).expect("merge");
    assert!(matches!(out.result, MergeResult::Merged(_)), "got {:?}", out.result);
    assert_eq!(out.carried, Some(1));
    let ledger = common::ledger_text(&fx);
    assert!(ledger.contains("approval carried over after sync: same 1 files, same contents"), "{ledger}");
}
```

(Add `ledger_text(fx) -> String` to `tests/common/mod.rs` if no such helper exists; it reads `progress.md` as `merges_the_reviewed_head_with_the_driver_message` does.)

The others, built the same way:

| Test | Setup | Expected |
|---|---|---|
| `a_changed_touched_file_after_sync_parks_again` | main also edits `docs/hello.txt` | `Parked` containing `risky`, `carried` is `None` |
| `a_changed_override_file_after_sync_parks_again` | main commits `.factory/override.toml` | `Parked` containing `risky` |
| `a_call_without_an_approval_parks_after_sync` | `merge_stage(&fx.driver, &fx.id)` | `Parked` containing `risky` |
| `a_carry_over_runs_the_final_gate` | the final checks fail on the head (use the fixture knob the existing final-gate tests use) | `Parked`, no merge, main tip unchanged |
| `a_carry_over_writes_the_gate_line_and_the_event` | as the full example, with the event capture the existing engine log tests use | `approve` gate line `pass` with `by` `user`, event `merge.approval_carried` with `files` 1, no `approve` line with `by` `auto`, and no `auto-merge approved` ruling in the ledger |

- [ ] **Step 3: Run the tests and expect them to fail.** Run `cargo test -j4 -p factory-engine --test merge approval`. Expected: `cannot find struct, variant or union type 'Approval'` and `cannot find function 'merge_stage_approved'`.

- [ ] **Step 4: Implement** the types, `merge_stage_approved` and the carry-over. Thread `Option<Approval>` through `try_merge` into the sync call (add a variant or parameter of `sync_with`; `sync_stage`, `sync_requested*` and every other caller pass `None`). `ApprovedMerge::carried` is set by the sync that carried the approval. Keep `merge_stage` as the `None` wrapper.

- [ ] **Step 5: Run the tests and expect them to pass.** Run `cargo test -j4 -p factory-engine`. Expected: all pass, including the 5 new ones and the existing sync and merge tests. Then run `cargo fmt` and `cargo clippy -j4 -p factory-git -p factory-engine -- -D warnings`.

### Task 3: Wire the approve command and document it

**Files:**
- Modify: `crates/factory-cli/src/commands.rs`, `docs/reference/software-factory.md`
- Test: `crates/factory-cli/tests/new_to_merged.rs`, `crates/factory-cli/tests/operator_events.rs`

**Interfaces:**
- Consumes: `Approval`, `ApprovedMerge`, `merge_stage_approved` (added by the engine task), `outcome_lines::merged_line`, the fixtures `Fixture::with_risk_path`, `parked_without_review` and the event helpers in `operator_events.rs`.
- Produces: `approve` builds `Some(Approval { head, base })` from the job it read before the merge, calls `merge_stage_approved`, and when `carried` is `Some(n)` prefixes the output with `the base moved, your approval carried over (same <n> files, same contents)` and a newline before the merge line.

- [ ] **Step 1: Read.** Read `approve` in `crates/factory-cli/src/commands.rs` (around lines 799 to 960), the risky approve tests near `approve_without_review_merges_and_the_ledger_says_so` in `new_to_merged.rs`, and `approve_logs_operator_approve` in `operator_events.rs`.

- [ ] **Step 2: Write the failing tests.**
  - `approve_prints_the_carry_over_line_and_merges` in `new_to_merged.rs`: build a parked risky job with `Fixture::with_risk_path("docs/**")`, move main by committing an unrelated file, run `approve 1`, and assert the output contains `your approval carried over (same 1 files, same contents)` and ends with a line that starts with `merged`.
  - `approve_logs_the_carry_over_event` in `operator_events.rs`: the same setup, then assert one `merge.approval_carried` event with `files` 1, found as `approve_logs_operator_approve` finds its event.

- [ ] **Step 3: Run the tests and expect them to fail.** Run `cargo test -j4 -p factory-cli --test new_to_merged approve_prints_the_carry_over_line_and_merges` and the same for the other test. Expected: the first fails on the missing text and the job parking; the second fails on the missing event.

- [ ] **Step 4: Implement** the `approve` change, and add one paragraph to the approve and merge sections of `docs/reference/software-factory.md`: when the base moved and the job's change is the same (same paths, same file bytes, same `.factory/override.toml`), the approval carries over inside that run and the command prints the line, a ledger ruling, an `approve` gate line and the `merge.approval_carried` event; any other case parks with `after sync: risky diff` as before, and `retry` and `run` never carry an approval.

- [ ] **Step 5: Run the checks.** Run `cargo test -j4 -p factory-cli` (expected: all pass), then `cargo fmt` and `cargo clippy -j4 -p factory-cli -- -D warnings`.

Next plan: none
