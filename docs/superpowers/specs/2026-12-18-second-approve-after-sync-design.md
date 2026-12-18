# Keep a user's approval when a sync leaves the job's change identical

**Commit:** feat(merge): carry an approval over a clean sync

## Goal

When a user approves a risky job and the sync that follows leaves the job's own change identical, the same `factory approve` run merges instead of parking for a second approve.

## Overview

`factory approve <id>` records the approval and runs the merge. When the base branch moved in the meantime, the merge first syncs `main` into the job branch and re-reviews it. The sync review judges the job diff again, finds a risky path and parks the job with `after sync: risky diff`. The user must approve a second time, although the first approve already covered the same change. This happened on jobs 134, 136 and 137 (issue #178).

Approving a risky diff is a trust decision. So the carry-over rule is default-deny: it applies only when the driver can prove that the change the user approved is byte-for-byte the change that would merge, and it leaves a record that a reader can audit.

## Current state

| Part | Behaviour today | Where |
|---|---|---|
| Approve | records the ruling and the `approve` gate line, then calls `merge_stage` | `crates/factory-cli/src/commands.rs:953-955` |
| Merge loop | when the base moved, calls `sync_stage`; `Synced` loops again, `Parked` stops | `crates/factory-engine/src/merge.rs:496-509` |
| Sync | merges `main` into the branch, runs the checks and one review, then acts on the decision | `crates/factory-engine/src/sync.rs:293-335` |
| Risky decision after sync | `Decision::NeedsHuman { kind: RiskyDiff }` calls `park_after_sync`, which parks the job | `crates/factory-engine/src/sync.rs:310-334`, `crates/factory-engine/src/park.rs:163` |
| Auto merge decision | `apply` runs the final gate, then continues to the merge | `crates/factory-engine/src/review.rs:437-440` |
| Sync cap | `MAX_SYNCS` is 2 | `crates/factory-engine/src/merge.rs:14` |
| Git reads | `changed_paths(base, head)`, `merge_base(a, b)`, `file_at(commit, rel)` | `crates/factory-git/src/repo.rs:349,354`, `crates/factory-git/src/tip.rs:42` |
| Risk rules file | `.factory/override.toml` | `crates/factory-core/src/layout.rs:7` |

Gaps: the approval is never compared with the post-sync change, and nothing records an approval that outlived a sync.

## Non-goals

- A stored approval. The carry-over lives only inside one `factory approve` run. A later `retry` or a new run asks again.
- Any change to the checks, the review or the risk rules. The sync checks, the review and the final gate still run, and any other park still parks.
- A different rule for `--without-review`, `--override` or `--waive`: they use the same compare (see the edge cases).

## Design

### Flow

```
factory approve 136
  record approve (head H, base B) ......... as today
  merge_stage(approval = {H, B})
    base moved -> sync (merge main into the branch, new head H2)
      checks + sync review
        decision = RiskyDiff ?
          same_change(B, H, newbase, H2) and rules unchanged ?
            yes -> carry_approval: final gate, back to the approve stage, records
            no  -> park_after_sync, as today
```

### 1. The approval context

`approve` passes what it approved into the merge:

```rust
/// What the user approved: the job head and the base it was built on.
pub struct Approval { pub head: String, pub base: String }

/// The merge result, and the number of compared paths when the approval was carried over.
pub struct ApprovedMerge { pub result: MergeResult, pub carried: Option<usize> }

pub fn merge_stage_approved(driver: &Driver, id: &str, approval: Option<Approval>)
    -> Result<ApprovedMerge, EngineError>
```

`merge_stage(driver, id)` stays and calls the new function with `None`. `commands.rs` passes `Some(Approval { head: job.head, base: job.base })`, read before the merge. The context is passed through `try_merge` and `sync_with`; it is never written to disk. Every caller other than `approve` passes `None`, so no other path changes.

### 2. The same-change rule (default-deny)

```rust
impl Repo {
    /// True when the change `old_base..old_head` and the change `new_base..new_head`
    /// touch the same paths and every one of those files has the same bytes in both heads.
    pub fn same_change(&self, old_base: &str, old_head: &str,
                       new_base: &str, new_head: &str) -> Result<bool>
}
```

- The path sets of `changed_paths(old_base, old_head)` and `changed_paths(new_base, new_head)` must be equal. Renames list both paths, as `changed_paths` does.
- For every path in the set, the blob at `old_head` and the blob at `new_head` must be equal, or absent in both.
- Any git error gives `false`.

It reads contents, not patch text, so a line shift from an edit elsewhere in the same file does not count. A real change to a file the job touched does.

### 3. The risk rules must not have moved

The carry-over also needs the rules to be the same ones the user approved under. `file_at(old_base, ".factory/override.toml")` must equal `file_at(new_base, ".factory/override.toml")` (both absent counts as equal). The built-in risk list belongs to the binary, which does not change inside one run.

### 4. Where it applies

In `sync_with`, in the `Decision::NeedsHuman` arm, when `kind == ParkKind::RiskyDiff`, an approval is present and the rule in 2 and 3 holds, the job takes its own path, `Engine::carry_approval(files)`, not the `AutoMerge` path. It runs `final_gate()` so the final checks run on the exact head, moves the job to the approve stage, and writes only the records in section 5. It writes no `auto-merge` ruling and no `by: auto` gate line, because the sync review did not approve the diff and a reader must not see an automatic approve next to the user's. Every other kind of `NeedsHuman` (`ChecksFailed`, `ReviewFailed` and the rest) and `FixRound` behave as today.

### 5. Records

A carried-over approval writes three records and prints one line:

- Ledger ruling: `approval carried over after sync: same <n> files, same contents`.
- Gate line: `approve` with result `pass`, `by: user`, detail `approval carried over after sync: same <n> files, same contents`, through `record_approve`.
- Event: the engine logs `merge.approval_carried` with `job` and `files` at the moment it carries the approval over. (`operator.approve` is logged before the merge runs, so it cannot know.)
- Output: the command prints `the base moved, your approval carried over (same <n> files, same contents)` before the merge line, from `ApprovedMerge::carried`.

`<n>` is the number of paths in the compared set.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| Sync merges cleanly, job files unchanged | carried over, merge continues |
| `main` changed a file the job also changed | blob differs, parks as today |
| `main` changed a file only by line shift above the job's hunk, merged result differs | blob differs, parks as today |
| Sync conflicts | `Parked`, as today, no carry-over |
| `.factory/override.toml` differs between the bases | parks as today |
| Sync checks fail | `Parked` with `ChecksFailed`, as today |
| Sync review asks for changes | `FixRound`, as today |
| Sync review is `NeedsHuman` for another kind | as today |
| Final gate fails after the carry-over | the job parks, nothing merges |
| Git error while comparing | no carry-over, parks as today |
| `approve` of a job that needs no sync | no sync, no compare, nothing changes |
| Base moves twice (second sync) | the compare uses the same approved head and base, so a second sync can carry over as well, up to `MAX_SYNCS` |
| `approve --without-review`, `--override`, `--waive` | the same rule, the same records, with the ruling text of that approve unchanged |
| `retry`, `run`, any caller without an approval | `None`, parks as today |

## Testing

Unit tests in `crates/factory-git/src/repo.rs` (or the module that holds `changed_paths`), using the existing test repo helpers:

- `same_change_is_true_when_paths_and_bytes_match`
- `same_change_is_false_when_a_touched_file_changed_on_the_base`
- `same_change_is_false_when_the_path_sets_differ`
- `same_change_ignores_a_base_edit_in_an_untouched_file`
- `same_change_counts_a_deleted_file_as_absent_in_both`

Engine tests in `crates/factory-engine/tests/merge.rs`, built like the existing sync and risky-park tests there:

- `an_approved_risky_job_merges_after_a_clean_sync`
- `a_changed_touched_file_after_sync_parks_again`
- `a_changed_override_file_after_sync_parks_again`
- `a_carry_over_runs_the_final_gate`
- `a_call_without_an_approval_parks_after_sync` (the `retry` and `run` shape)
- `a_carry_over_writes_the_ledger_line_and_the_gate_line`

CLI tests in `crates/factory-cli/tests`:

- `approve_prints_the_carry_over_line_and_merges` in `new_to_merged.rs`, next to the risky approve test.
- `approve_logs_the_carry_over_event` in `operator_events.rs`.

Commands: `cargo test -j4 -p factory-git`, `cargo test -j4 -p factory-engine`, `cargo test -j4 -p factory-cli`, then `cargo fmt` and `cargo clippy -j4 -p factory-engine -p factory-git -p factory-cli`.

## Files changed

- `crates/factory-git/src/repo.rs`: `same_change` and its tests.
- `crates/factory-engine/src/merge.rs`, `sync.rs`: `Approval`, `merge_stage_approved`, the carry-over in `sync_with`, the records.
- `crates/factory-engine/src/gate_record.rs`: the carry-over detail, through `record_approve`.
- `crates/factory-cli/src/commands.rs`: pass the approval and print the line.
- Tests as listed.
- `docs/reference/software-factory.md`: a paragraph in the merge and approve sections.

## Constraints

- Default-deny: any doubt (an error, an absent value, a different path set) parks the job as today.
- Git stays behind `factory_git::Repo` (git2, no shell).
- The approval is never written to disk, and no new board or ledger field is required. The new event is optional output.
- Board, ledger and events are written only by the driver.
- Cargo runs with `-j4`, per crate, never `--workspace`.
- `crates/factory-engine/src/merge.rs`, `sync.rs` and `crates/factory-cli/src/commands.rs` are risk paths, so the job will park for the user's approval.

## Acceptance criteria

- An approved risky job whose base moved and whose sync leaves the same paths with the same file contents merges in the same `factory approve` run, with no second approve.
- A sync that changes any touched file, adds or removes a touched path, or changes `.factory/override.toml` still parks with `after sync: risky diff`.
- A carry-over runs the final gate on the exact head and merges nothing when it fails.
- A caller without an approval (`retry`, `run`) behaves as today.
- A carry-over writes the ledger ruling and the `approve: pass` gate line with `by: user`, logs `merge.approval_carried`, and prints the one extra line.
- `same_change` is false on any git error.

## Out of scope

- Storing the approval for a later `retry` (decided against).
- Carrying an approval across more than one `factory approve` run.
- Changing what the sync review or the risk classifier decide.

## Decisions

- What does an approval do after a sync? Options: only say it, carry it over when the change is identical, carry it over whenever the sync merge is clean. Chosen: carry it over when the change is identical. Decided by: user
- What does identical mean? Options: same files and same contents plus unchanged risk rules, same patch text byte for byte, only the risky files must match. Chosen: same files and same contents plus unchanged risk rules. Decided by: user
- How long does a carried-over approval last? Options: only inside that one approve run, a stored fingerprint for a later retry, both with an expiry. Chosen: only inside that one approve run. Decided by: user
- How is it recorded? Options: ledger, gate line and event with a printed line; ledger and printed line only; printed line only. Chosen: ledger, gate line and event with a printed line. Decided by: user
- Is the context passed in memory or stored? Options: in memory through `merge_stage_approved`, a file in the job folder. Chosen: in memory, so no stale state can exist. The user chose this with the same-run answer, whose text said nothing new is stored on disk. Decided by: user
