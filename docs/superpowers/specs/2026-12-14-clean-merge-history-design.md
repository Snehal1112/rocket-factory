# One commit per job on the base branch

This builds phase 2, the squash, of `2026-11-19-driver-commit-messages-design.md`. Where the two differ, this spec wins.

## Goal

After a job merges, the base branch holds exactly one new commit for it, with the reviewed files and the driver's message, and no `wip:` commit of the job.

## Overview

The driver saves a `wip:` commit after each task and each fix round, and then merges the job branch with a merge commit. So every working commit ends up in the base branch history. On 2026-12-14, 157 of the 1,329 commits on `main` started with `wip:`. The merge commit already holds the full message, so the working commits only add noise in `git log` and in GitHub's commit list.

The owner chose one commit per job on 2026-11-19. Phase 1 of that work, the messages, shipped. This is the rest.

## Current state

| What | Where | Today |
|---|---|---|
| The merge | `crates/factory-git/src/merge.rs`, `merge_no_ff` and `commit_merge` | A two-parent commit. The base branch is moved with `set_target`, without a check of its old value. |
| The merge step | `crates/factory-engine/src/merge.rs`, `try_merge` | Scope, base state, branch tip, busy check, sync, message, merge lock, base state again, cancel and lease check, merge. |
| Is the job merged | `Repo::base_state` (`state.rs`), `Repo::is_merged` (`repo.rs`) | The reviewed head is an ancestor of the base branch. |
| Safe to remove a branch | `Repo::remove_worktree` (`worktree.rs`) | The branch tip is an ancestor of the base branch, unless forced. |
| After the merge | `cleanup_after_merge` (`crates/factory-engine/src/cleanup.rs`) | Deletes the worktree and the job branch. `cleanup_on_merge` is true by default. |
| Costs | `crates/factory-engine/src/costs.rs` | Reads the diff `base..head` of merged jobs, so the head commit must still exist. |

The gap: after a squash the reviewed head is not an ancestor of the base branch, so the three checks in the middle would say "not merged", and after the cleanup nothing would keep the reviewed head.

## Non-goals

- No change to reviews, fix rounds, checks, approve, retry, rework, or how a sync decides.
- No change to the text of the merge message.
- No `wip:` commit that is already on a base branch is removed.

## Design

```
job branch:   base - wip - wip - wip            (reviewed head)
                                     \ same files
base branch:  base ---------------------- job commit
refs/factory/jobs/135-x    -> reviewed head
refs/factory/landed/135-x  -> job commit
```

### 1. The two refs

- `<name>` is the job branch without its leading `factory/`. Branch `factory/135-x` gives `135-x`, and `factory/web/135-x` gives `web/135-x`. A branch without that prefix is used whole.
- `refs/factory/jobs/<name>` points to the reviewed head. It keeps the working commits for a person and for `factory costs`.
- `refs/factory/landed/<name>` points to the commit on the base branch that holds the job's files.
- New in `factory-git`: `pub fn record_landed(&self, branch: &str, head: &str, landed: &str) -> Result<()>` writes both refs and replaces older values.
- The driver never deletes them. `factory cleanup` leaves them. `git log`, `git branch` and a plain `git push` do not show or send them. `git log --all` shows them, and `git push --mirror` sends them.
- A person looks inside a job with `git log main..refs/factory/jobs/135-x`.

### 2. The rule "the job landed"

`pub fn landed(&self, branch: &str, head: &str) -> Result<bool>` is true only when all of these hold:

1. `refs/factory/landed/<name>` exists and points to a commit.
2. That commit is the base branch tip or one of its ancestors.
3. Its tree is the tree of `head`.

A missing ref, or a ref whose commit cannot be found, gives `false`. Rule 2 makes a leftover ref harmless. Rule 3 keeps new work safe: when a rework adds commits after a landed merge, the trees differ and the job is not merged.

Three checks use it, next to today's ancestor test, which stays for older jobs and for a merge by hand:

- `base_state(&self, branch: &str, base: &str, head: &str)` gives `Merged` when the head is an ancestor of the base branch or the job landed.
- `is_merged(&self, branch: &str, base: &str, head: &str)` gives `Some(base tip)` in the same two cases.
- `remove_worktree` accepts a branch whose tip is an ancestor of the base branch, or whose tip landed. The check for uncommitted and untracked files does not change.

No other path needs to know about the refs, and there is no new board field.

### 3. The squash

`merge_squash(&self, branch: &str, head_sha: &str, message: &str) -> Result<MergeOutcome>` replaces `merge_no_ff`, which is removed. In order:

1. Refuse when the branch tip is not `head_sha`, with today's text.
2. Refuse when the main checkout is busy (`preflight_main`).
3. Return the new outcome `MergeOutcome::BaseMoved` when the base tip is not an ancestor of the head. This keeps the squash from undoing newer commits.
4. When the base tip and the head have the same tree, call `record_landed` with the base tip and return `UpToDate`.
5. Write one commit in the object store: its only parent is the base tip, its tree is the head's tree. It is signed as today, through `write_commit`. Check its parent and tree, and refuse when they are wrong.
6. Call `record_landed(branch, head, commit)`.
7. Check the new tree out with the safe checkout. A file in the way refuses the merge as today.
8. Move the base branch with `reference_matching`, which expects the old base tip. When someone committed in between, put the checkout on the current base tip and return `BaseMoved`. Any other error restores the checkout and is returned.

`commit_merge` stays as it is for syncs.

### 4. The merge step

In `try_merge`:

- It passes `job.branch` to `base_state`, in both places.
- **The files are already there.** Right after the first `base_state`, when the state is `Current` or `MainMoved` and the base tip has the head's tree (`Repo::same_tree`), the driver calls `record_landed` with the base tip, writes the ledger line `the files of this job were already on <base>, no commit added`, and ends as merged with the base tip. This runs before the branch tip is read, so a branch that was deleted after a squash merge on GitHub also works.
- `merge_no_ff` becomes `merge_squash`. `Merged` ends as today. `UpToDate` is the same case as above, found under the lock, and gets the same ledger line and result. `BaseMoved` goes to the next turn of the loop, which syncs. `Conflict` and `Refused` park as today.
- The existing limit of `MAX_SYNCS` still ends the loop.

Everything after a merge runs in both cases: ledger ticks, gate lines, tickets, follow-ups, cleanup and the next plan. In `sync.rs`, `BaseMoved` parks as `sync refused: the base branch moved`. It cannot happen there today, but the match must cover it.

### 5. Example

```
5bb26b3 fix(intake): hold the lease and settle old claims
391e7a9 feat(intake): say why a pass gave up
583d646 docs(specs): record the owner's draft text choice
```

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| Crash before the refs are written | Nothing landed. The next run merges again. |
| Crash after the refs, before the base branch moves | The landed commit is not on the base branch, so the job is not merged. The next run merges again and replaces the refs. If the checkout was already changed, the run parks as busy, as today (#90). |
| Crash after the base branch moved, before the board | `base_state` gives `Merged`. The job is finished and no second commit is made. |
| The refs cannot be written | The merge fails and parks. The base branch did not move. |
| A commit lands on the base branch during the merge | `BaseMoved`. That commit stays, and the driver syncs. |
| The job was squash-merged by hand, with the same files | Merged, no commit, one ledger line. |
| The same, but the base branch has newer commits as well | The trees differ, so the driver syncs first. After the sync they are the same, and the job ends as merged. A sync conflict parks as today. |
| The job was merged by hand with a merge commit or fast-forward | Merged through the ancestor test, as today. |
| The branch has commits that were not reviewed, and the reviewed files are already there | Merged. The cleanup keeps the branch and reports it, because its tip did not land. |
| Rework after a landed merge | The new head has another tree, so it is not merged. It syncs and lands as its own commit. When the rework changed the same lines as the landed commit, the sync can conflict and parks, as any sync conflict does. |
| A landed job is reverted later | It still counts as merged, as today. |
| A job was started by an older driver | It is squashed at its next merge. |
| A job was merged by an older driver | The ancestor test still finds it, so `factory cleanup` works. |

## Testing

Run `cargo test -j4 -p factory-git` and `-p factory-engine`, `-p factory-cli`.

- `factory-git/tests/merge.rs`: `merge_squash_adds_one_commit_with_the_reviewed_tree`, `merge_squash_records_both_refs`, `merge_squash_is_signed_when_signing_is_on`, `merge_squash_reports_a_moved_base`, `merge_squash_adds_nothing_when_the_files_are_there`, and the four refusal tests of `merge_no_ff` (tip, untracked file, busy, unchanged base) on the new function.
- `factory-git`, unit test in `merge.rs`: `a_commit_in_the_window_is_kept`, where the base branch moves between the checkout and the move.
- `factory-git/tests/landed.rs` (new): `a_landed_commit_counts_as_merged`, `a_ref_off_the_base_is_not_landed`, `a_new_tree_is_not_landed`, `a_missing_ref_is_not_landed`, `two_projects_keep_their_own_refs`, `a_landed_branch_can_be_removed`, `a_branch_with_new_commits_is_kept`.
- `factory-engine/tests/merge.rs`: `a_job_lands_as_one_commit_without_wip_commits`, `a_crash_after_the_landing_adds_no_second_commit`, `a_crash_before_the_landing_merges_again`, `files_already_on_the_base_end_as_merged`, `a_hand_squash_with_newer_commits_syncs_and_ends_as_merged`, `a_deleted_branch_after_a_hand_squash_ends_as_merged`, `a_rework_after_a_landing_lands_again`, `the_cleanup_after_a_squash_removes_the_branch_and_keeps_the_refs`.
- `factory-engine`, `costs`: `a_squashed_job_keeps_its_diff_counts`, after the cleanup.
- Tests that look for two parents change to one commit per job: `factory-engine/tests/runloop.rs`, `factory-engine/tests/notion_source.rs`, `factory-engine/tests/merge.rs`, `factory-cli/tests/support/mod.rs` and `factory-cli/tests/e2e.rs`.

## Files changed

- `crates/factory-git/src/`: `merge.rs`, `repo.rs`, `state.rs`, `worktree.rs`
- `crates/factory-engine/src/`: `merge.rs`, `cleanup.rs`, `sync.rs`
- The tests above
- `docs/reference/software-factory.md` (the merge, crash and cleanup text, the test walk at its end, and how to look inside a job), `docs/guides/getting-started.md`, `docs/guides/factory-user-guide.md`, `CLAUDE.md` (the `factory-git` line), `journeybook/src/data/journeys-d-e.ts`

## Constraints

- Git only through `git2`, never the `git` binary.
- No new board field, no new setting and no new dependency.
- The base branch is never pushed and its history is never rewritten.
- Fail closed: when in doubt the base branch does not move and no branch is deleted.

## Acceptance criteria

- A job with three tasks and one fix round adds exactly one commit to the base branch. Its parent is the old base tip and its tree is the tree of the reviewed head.
- No `wip:` commit and no sync commit of a new job can be reached from the base branch.
- The commit has the same message as today's merge commit.
- After the automatic cleanup the job branch is gone, and `refs/factory/jobs/<name>` still shows its working commits.
- A crash after the base branch moved gives a merged job and no second commit.
- A commit that lands on the base branch during the merge is never lost.
- A job whose files are already on the base branch ends as merged, with no new commit and one ledger line.
- A branch with commits that did not land is not removed without `--discard-commits`.
- Jobs merged by an older driver can still be cleaned up.

## Out of scope

- The half-done checkout after a crash between the checkout and the move of the base branch (#90).
- Removing old refs. They cost little, and a person can delete them with `git update-ref -d`.

## Decisions

- How does a finished job land on the base branch? Options: one squashed commit per job; fold the working commits into one and keep the merge commit; keep every commit with a real name; change nothing and use `git log --first-parent`. Chosen: one squashed commit per job, as chosen on 2026-11-19. Decided by: user
- What happens to the `wip:` commits already on the base branch? Options: leave them; rewrite the history. Chosen: leave them, because most of them are pushed and a rewrite breaks tags and clones. Decided by: user
- What happens to a job's working commits after the merge? Options: keep the reviewed head under a hidden ref; let them go; keep the job branch. Chosen: a hidden local ref `refs/factory/jobs/<name>`. Decided by: user
- How does a restarted driver know that the merge commit landed? Options: a second hidden ref written before the base branch moves; a board field; a search of the base branch history. Chosen: the hidden ref `refs/factory/landed/<name>`, with the base branch having the final say. Decided by: user
- Is the new merge a setting? Options: every project with no setting; a setting with squash as the default; a setting that is off by default. Chosen: every project, no setting, because a second merge path doubles what can go wrong. Decided by: user
- What if the job's files are already on the base branch at the merge? Options: mark the job merged with no commit; park it; add an empty commit. Chosen: mark it merged with no commit and a ledger line, only when the trees are the same. Decided by: user
- How are the hidden refs named? Options: by job id; by the branch name without `factory/`. Chosen: the branch name, because two projects in one repository can have the same job id. Decided by: user
- Is a landed commit enough to call a job merged? Options: the landed commit is on the base branch; that and the same files as the head. Chosen: both, so that work added by a rework is never taken as merged. Decided by: user
- When are the hidden refs removed? Options: never by the driver; by `factory cleanup`. Chosen: never, because the automatic cleanup runs right after each merge. Decided by: user
