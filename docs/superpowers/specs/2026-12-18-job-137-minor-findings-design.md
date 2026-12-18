# Keep edits when main moves mid-merge

## Goal

When `main` moves during a squash merge, the driver no longer overwrites uncommitted edits to tracked files, and a test reaches the `BaseMoved` retry arm of the merge stage.

## Overview

The code review of job 137 (clean-merge-history) left two minor findings that its builder declined, because the spec put the half-done checkout out of scope (#90). Issue #181 holds them; its last two bullets repeat the first two.

1. `move_base` checks the job commit out, then moves the base branch ref only if the ref is still where it was. When someone committed to `main` in that window the ref has moved, and `move_base` runs a forced `restore` onto the new tip. A person's uncommitted edit to a tracked file in the main checkout, made after the job commit was checked out, is overwritten. Their commit is safe. The window is a few milliseconds.
2. No engine test reaches `MergeOutcome::BaseMoved => continue` in the merge stage. The git test `a_commit_in_the_window_is_kept` covers the guard that keeps the other commit, and `MAX_SYNCS` stops the loop.

## Current state

| Part | Behaviour today | Where |
|---|---|---|
| `move_base` | moves the ref with a compare-and-swap; on `ErrorCode::Modified` it reads the current tip, calls `restore` (a forced checkout) and returns `Ok(false)` | `crates/factory-git/src/merge.rs:197-215` |
| `restore` | forced checkout, best effort | `crates/factory-git/src/merge.rs:41-46` |
| Caller | `merge_squash` maps `false` to `MergeOutcome::BaseMoved` | `crates/factory-git/src/merge.rs:180-186` |
| Existing test | `a_commit_in_the_window_is_kept` calls `move_base` directly after a forced checkout | `crates/factory-git/src/merge.rs:233` |
| `BaseMoved` | `MergeOutcome` variant; `merge_squash` also returns it when the base tip is not an ancestor of the head | `crates/factory-git/src/merge.rs:26`, `:161` |
| Engine arm | `MergeOutcome::BaseMoved => continue`, so the next loop turn sees `MainMoved` and syncs | `crates/factory-engine/src/merge.rs:602` |
| Loop cap | `MAX_SYNCS = 2`, `for _ in 0..=MAX_SYNCS` | `crates/factory-engine/src/merge.rs:13`, `:463` |
| Driver repo | `Driver::repo()` is public | `crates/factory-engine/src/compat.rs:618` |

Gaps: the restore can destroy uncommitted work, and the engine arm has no test. Note that a plain safe checkout would not work in `move_base`: the ref has already moved, so `HEAD` is the new tip, and every file of the job commit would look like a local edit to git.

## Non-goals

- No change to `checkout_safe` (the first checkout before the ref moves already refuses on local files).
- No rework of how a half-done checkout is detected on the next job (#90).
- No trait or fake for git in the engine.

## Design

```
merge_squash
  -> checkout_safe(created)            (unchanged)
  -> move_base(ref, ours, created)
       ref moved as expected           -> Moved
       ref moved by someone else
         a tracked file differs from both `created` and the new tip -> Refused(files)   <- new
         no such file                                               -> restore(current tip), RefMoved
  -> Moved      => MergeOutcome::Merged
     RefMoved   => MergeOutcome::BaseMoved
     Refused    => MergeOutcome::Refused { reason }
```

### 1. A restore that never drops edits

```rust
/// What `move_base` did with the base branch ref.
enum BaseMove {
    Moved,
    RefMoved,
    Refused(String),
}
fn move_base(repo: &Repository, branch_ref: &str, ours: &Commit<'_>, new: &Commit<'_>) -> Result<BaseMove>
```

On `ErrorCode::Modified`, `move_base` first diffs the tree of `new` (the job commit that was just checked out) against the working directory, tracked files only. A listed file is at risk only when its content also differs from the same path in the current tip (a path the tip does not have counts as different when the file exists). A file that matches the current tip is not an edit: it is the other person's own commit, made from this checkout. When no file is at risk, nothing local can be lost: it calls `restore` onto the current tip as today and returns `RefMoved`. When it lists files, it touches nothing and returns `Refused` with the reason:

```
main moved during the merge and these tracked files have edits: a.txt, b.txt; check them with git status, then retry the job
```

The file list is sorted and holds at most 10 names, then `and <n> more`. The ref stays on the other person's commit and the job commit is not landed, so the next merge sees a moved base and syncs. `merge_squash` maps `Refused` to `MergeOutcome::Refused { reason }`, which the engine parks as `merge refused: <reason>`.

Example: the other person commits `a.txt` from the main checkout itself. `a.txt` differs from the job commit but equals the new tip, so the merge restores as today and returns `BaseMoved`.

Example: the person edits `Cargo.toml` in the main checkout after the job commit was checked out, and a second person commits to `main` in the same moment. The merge parks with `merge refused: main moved during the merge and these tracked files have edits: Cargo.toml; ...`. `Cargo.toml` keeps the edit.

### 2. A one-shot test hook

```rust
/// Test hook: the next `merge_squash` returns `BaseMoved` and changes nothing, once.
#[doc(hidden)]
pub fn fail_next_merge_squash_with_base_moved(&self)
```

`Repo` gets a private `AtomicBool` field, off by default, set by this method. `merge_squash` swaps it to false at its start and, when it was set, returns `Ok(MergeOutcome::BaseMoved)` before it reads anything. The hook is documented as test-only and is never called in production code.

The engine test calls `fx.driver.repo().fail_next_merge_squash_with_base_moved()`, runs `merge_stage`, and expects `MergeResult::Merged`: the arm continued, the loop checked the base again, and the second squash merged.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| Main moved in the window, no tracked edits | restore onto the new tip, `BaseMoved`, the next turn syncs (as today) |
| Main moved in the window, tracked edits | `Refused`, files and edits untouched, ref on the other commit |
| The other commit was made from the main checkout, so its files sit in the workdir | not an edit, restore as today, `BaseMoved` |
| A tracked file edited and also changed by the other commit | the content differs from the tip, so it is at risk and the merge refuses |
| Untracked files in the workdir | not counted, as `restore` already leaves them alone |
| More than 10 edited files | the first 10 names, then `and <n> more` |
| The diff itself fails | the error is returned as a git error; nothing is restored |
| Hook set but `merge_squash` never called | stays set; a new `Repo` starts unset |
| Hook set and called | one `BaseMoved`, then normal behaviour |

## Testing

In `crates/factory-git/src/merge.rs` (unit tests next to `a_commit_in_the_window_is_kept`, same setup but with a tracked `keep.txt` in the first commit):

- `a_commit_in_the_window_is_kept` (unchanged result: `RefMoved`)
- `an_edit_made_in_the_window_is_not_overwritten` (edit `keep.txt` after the checkout, then `move_base`: `Refused`, the file still holds the edit, the ref is on the person's commit)
- `the_refusal_names_the_edited_files` (two edited files appear sorted in the reason)
- `more_than_ten_edited_files_are_counted` (12 edited files give 10 names and `and 2 more`)
- `an_untracked_file_does_not_stop_the_restore`
- `a_commit_made_from_the_checkout_is_not_an_edit` (the other commit is made through the main checkout's index and workdir; `move_base` returns `RefMoved`)

In `crates/factory-engine/tests/merge.rs`:

- `a_base_moved_squash_is_retried_and_merges` (uses `approved_job`, the hook, then `merge_stage`; expects `MergeResult::Merged`)

Commands: `cargo test -j4 -p factory-git`, `cargo test -j4 -p factory-engine --test merge`.

## Files changed

- `crates/factory-git/src/merge.rs`: `BaseMove`, `move_base`, the `merge_squash` mapping, the hook check, unit tests.
- `crates/factory-git/src/repo.rs`: the hook field and method.
- `crates/factory-engine/tests/merge.rs`: the retry test.
- `docs/reference/software-factory.md`: one sentence in the merge section.

## Constraints

- `crates/factory-git/src/merge.rs`, and likely `repo.rs`, are risk paths, so the job parks for `factory approve <id>`.
- Git is never shelled out to: use `git2` only.
- The hook is `#[doc(hidden)]` and never called outside tests.
- Cargo runs with `-j4` per crate, never `--workspace` or `--all`.

## Acceptance criteria

- A tracked edit made in the race window survives, and the merge returns a refusal that names the file.
- With no tracked edit, the restore and the `BaseMoved` result are as before, including when the other commit was made from the main checkout.
- More than 10 edited files are listed as 10 names and a count.
- The engine test reaches the `BaseMoved => continue` arm and ends in `MergeResult::Merged`.
- The hook fires once and then the repo behaves normally.
- The merge section of `docs/reference/software-factory.md` mentions the refusal.

## Out of scope

- The half-done checkout left after a crash (#90).
- Any change to the squash commit, the hidden refs or the sync.

## Follow-ups

None.

## Decisions

- Which of the two findings are fixed? Options: both in one job; finding 1 only; finding 2 only. Chosen: both. Decided by: user
- What state is left when the restore would overwrite edits? Options: return `Refused` and leave the files alone; restore only the files without edits; keep the forced restore. Chosen: return `Refused` and leave the files alone. Decided by: user
- How does the engine test reach the arm? Options: a one-shot test hook on `Repo`; a thread that races a commit; a trait with a fake; skip it. Chosen: the one-shot test hook. Decided by: user
- How are edits detected? Options: a file at risk when it differs from both the job commit and the current tip; a diff against the job commit only; a diff against the current tip only. Chosen: differs from both, so the other person's own commit from this checkout is never a false refusal. Decided by: user
- Safe checkout or a diff? Options: `cb.safe()`; a diff. Chosen: a diff, because after the ref moved `HEAD` is the new tip and a safe checkout would treat the job files as edits. Decided by: call
