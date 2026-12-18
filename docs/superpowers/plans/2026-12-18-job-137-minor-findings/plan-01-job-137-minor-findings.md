# Job 137 Minor Findings Implementation Plan

> **Spec:** docs/superpowers/specs/2026-12-18-job-137-minor-findings-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A squash merge never overwrites uncommitted tracked edits when main moves in the race window, and a test reaches the `BaseMoved` retry arm.

**Commit:** fix(merge): keep edits when main moves mid-merge

**Architecture:** `move_base` in `factory-git` returns a three-way `BaseMove`. When the ref moved, it diffs the job commit's tree against the working directory and refuses instead of restoring when a tracked file differs from both the job commit and the current tip. A one-shot test hook on `Repo` makes `merge_squash` return `BaseMoved` once, so an engine test can reach the retry arm.

**Tech Stack:** Rust, `git2` (no shelling out to git), `tempfile`, the engine fixtures in `crates/factory-engine/tests/common`.

## Global Constraints

- Git is never shelled out to: use `git2` only.
- The test hook is `#[doc(hidden)]` and never called outside tests.
- With no tracked edits, the restore and the `BaseMoved` result are as before. A file that equals the current tip is not an edit.
- A refusal touches no file and leaves the ref on the other person's commit.
- Cargo runs with `-j4` per crate, never `--workspace` or `--all`.
- Tests use `.expect("...")` and `expect_err`, never the unwrap call.
- No new file in `crates/` outside `tests/`.

## Review Focus

1. A commit the other person made from the main checkout is not an edit. Pinned by `a_commit_made_from_the_checkout_is_not_an_edit`.
2. Untracked files in the working directory never stop the restore. Pinned by `an_untracked_file_does_not_stop_the_restore`.
3. A long list of edited files is cut to 10 names plus a count. Pinned by `more_than_ten_edited_files_are_counted`.
4. The refusal names the files sorted, so two runs print the same text. Pinned by `the_refusal_names_the_edited_files`.
5. The hook fires once, then the repo behaves normally. Pinned by `a_base_moved_squash_is_retried_and_merges`, which must end in `Merged`.

## File Structure

- `crates/factory-git/src/merge.rs`: `BaseMove`, `move_base`, the `merge_squash` mapping, the hook check and the unit tests.
- `crates/factory-git/src/repo.rs`: the hook field and method.
- `crates/factory-engine/tests/merge.rs`: the retry test.
- `docs/reference/software-factory.md`: one sentence.

### Task 1: Refuse instead of overwriting edits

**Files:**
- Modify: `crates/factory-git/src/merge.rs`

**Interfaces:**
- Consumes: `move_base(repo, branch_ref, ours, new) -> Result<bool>` (`merge.rs:197`), `restore`, and the caller in `Repo::merge_squash`.
- Produces: `enum BaseMove { Moved, RefMoved, Refused(String) }` and `fn move_base(...) -> Result<BaseMove>`. `merge_squash` maps `Moved` to `Merged`, `RefMoved` to `BaseMoved` and `Refused(reason)` to `MergeOutcome::Refused { reason }`.

- [ ] **Step 1: Read.** Read `move_base`, `restore`, `checkout_safe`, `merge_squash` and the test `a_commit_in_the_window_is_kept` in `crates/factory-git/src/merge.rs`.

- [ ] **Step 2: Write the failing tests** in the tests module of `merge.rs`. Set up as `a_commit_in_the_window_is_kept` does, except the first commit holds a tracked `keep.txt` (and a second tracked file where a test needs one) and the job tree keeps it. One full example:

```rust
#[test]
fn an_edit_made_in_the_window_is_not_overwritten() {
    // Same setup as a_commit_in_the_window_is_kept, with keep.txt tracked in `ours` and `new`.
    std::fs::write(dir.path().join("keep.txt"), "mine\n").expect("edit");
    let moved = move_base(&repo, "refs/heads/main", &ours, &new).expect("move");
    let BaseMove::Refused(reason) = moved else { panic!("expected a refusal") };
    assert!(reason.contains("keep.txt"), "{reason}");
    assert_eq!(std::fs::read_to_string(dir.path().join("keep.txt")).expect("read"), "mine\n");
    let tip = repo.find_reference("refs/heads/main").expect("main");
    assert_eq!(tip.target(), Some(theirs));
}
```

The others:

| Test | Setup | Expected |
|---|---|---|
| `a_commit_in_the_window_is_kept` | as today, no edits | `RefMoved`, the person's file is there, the job file is gone, `statuses` is empty |
| `the_refusal_names_the_edited_files` | edit `b.txt` then `a.txt` (both tracked) | the reason holds `a.txt, b.txt` in that order |
| `more_than_ten_edited_files_are_counted` | 12 tracked files, all edited | the reason holds 10 names and `and 2 more` |
| `an_untracked_file_does_not_stop_the_restore` | write an untracked `scratch.txt` | `RefMoved`, and `scratch.txt` still exists |
| `a_commit_made_from_the_checkout_is_not_an_edit` | the other commit is made through the checkout: write `person.txt`, add it to the index and commit on main, so the workdir already holds it | `RefMoved`, no refusal, `statuses` is empty |

- [ ] **Step 3: Run them and expect failure.** Run `cargo test -j4 -p factory-git merge`. Expected: `cannot find type 'BaseMove' in this scope`.

- [ ] **Step 4: Implement** `BaseMove` and the new `move_base`. On `ErrorCode::Modified`, diff the tree of `new` against the working directory with `diff_tree_to_workdir` (tracked files only, untracked files not included), then keep only the paths whose workdir content also differs from the same path in the current tip (`Oid::hash_file` of the file against the tip's tree entry; a file the tip lacks counts as different, and so does a file deleted from the workdir that the tip holds). Sort the kept paths. Empty: call `restore` onto the current tip and return `RefMoved`. Not empty: return `Refused` with `main moved during the merge and these tracked files have edits: <names>; check them with git status, then retry the job`, with at most 10 names and then `and <n> more`. Update `merge_squash` for the three results. Any other error keeps today's path.

- [ ] **Step 5: Run the tests and expect them to pass.** Run `cargo test -j4 -p factory-git`. Expected: all pass, including the 4 new tests and the unchanged `a_commit_in_the_window_is_kept`.

### Task 2: The test hook and the engine test

**Files:**
- Modify: `crates/factory-git/src/repo.rs`, `crates/factory-git/src/merge.rs`, `docs/reference/software-factory.md`
- Test: `crates/factory-engine/tests/merge.rs`

**Interfaces:**
- Consumes: `Repo`, `Repo::merge_squash`, `Driver::repo() -> &Repo`, the fixture `common::approved_job()`.
- Produces: `#[doc(hidden)] pub fn fail_next_merge_squash_with_base_moved(&self)` on `Repo`, backed by a private `AtomicBool` field that starts false in every constructor.

- [ ] **Step 1: Read.** Read `Repo` and its constructors in `crates/factory-git/src/repo.rs`, and `approved_job` in `crates/factory-engine/tests/common/mod.rs`.

- [ ] **Step 2: Write the failing test** in `crates/factory-engine/tests/merge.rs`:

```rust
#[test]
fn a_base_moved_squash_is_retried_and_merges() {
    let fx = common::approved_job();
    fx.driver.repo().fail_next_merge_squash_with_base_moved();
    let before = common::main_tip(&fx.main);
    let MergeResult::Merged(sha) = merge_stage(&fx.driver, &fx.id).expect("merge") else {
        panic!("expected a merge after the retry");
    };
    assert_ne!(sha, before);
    let job = fx.driver.job(&fx.id).expect("job");
    assert_eq!(job.stage, factory_core::Stage::Merged);
}
```

- [ ] **Step 3: Run it and expect failure.** Run `cargo test -j4 -p factory-engine --test merge a_base_moved`. Expected: `no method named 'fail_next_merge_squash_with_base_moved' found`.

- [ ] **Step 4: Implement** the field, the method and the check. `merge_squash` swaps the flag to false at its very start and returns `Ok(MergeOutcome::BaseMoved)` when it was true, before it reads anything. Document the method as test-only.

- [ ] **Step 5: Add one sentence** to the merge paragraph at `docs/reference/software-factory.md` (the one that says the driver moves the base branch only while its tip is still the old one): when main moves in that window and the main checkout has uncommitted tracked edits, the merge parks as `merge refused` and names the files, and the edits stay.

- [ ] **Step 6: Run the tests and expect them to pass.** Run `cargo test -j4 -p factory-engine --test merge` and `cargo test -j4 -p factory-git`. Expected: all pass.

Next plan: none
