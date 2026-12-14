# One commit per job on the base branch

> **Spec:** docs/superpowers/specs/2026-12-14-clean-merge-history-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A merged job adds exactly one commit to the base branch, and its working commits stay readable under a hidden ref.

**Commit:** feat(merge): land each job as one commit

**Architecture:** `factory-git` gets two refs per job and one rule, `landed`, that the three "is it merged" checks use next to the ancestor test. `merge_squash` replaces `merge_no_ff`: one parent, the tree of the reviewed head, and a move of the base branch that expects the old tip. `try_merge` in `factory-engine` calls it and ends a job whose files are already on the base branch as merged.

**Tech Stack:** Rust, git2.

## Global Constraints

- Run cargo from the repo root with `-j4` and `-p <crate>`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")` and `expect_err`.
- Code comments are short full sentences that end with a period. No emojis.
- Before finishing a task run `cargo fmt -p <crate>` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings` for each crate touched.
- Git only through `git2`, never the `git` binary.
- No new board field, no new setting, no new dependency and no new file under any `src/` folder.
- Fail closed: when in doubt the base branch does not move and no branch is deleted.
- The ancestor test stays in every check, for jobs of older drivers and merges by hand.
- `commit_merge` keeps its behaviour, because syncs use it.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-git/src/repo.rs` | the ref names, `record_landed`, `landed`, `is_merged` |
| `crates/factory-git/src/state.rs` | `base_state` with the landed rule |
| `crates/factory-git/src/worktree.rs` | `remove_worktree` with the landed rule |
| `crates/factory-git/src/merge.rs` | `merge_squash`, `BaseMoved`, the guarded move of the base branch |
| `crates/factory-git/tests/landed.rs` (new) | the landed rule and the removal of branches |
| `crates/factory-engine/src/merge.rs` | the merge step |
| `crates/factory-engine/src/cleanup.rs`, `sync.rs` | the new `is_merged` argument, the new outcome |
| `docs/`, `CLAUDE.md`, `journeybook/src/data/journeys-d-e.ts` | the text about merge commits |

## Review Focus

1. A rework adds commits after the job landed. It must not count as merged, or the new work is lost. Pinned by `a_new_tree_is_not_landed` and `a_rework_after_a_landing_lands_again`.
2. Someone commits on the base branch while the driver merges. Their commit and their files must stay. Pinned by `a_commit_in_the_window_is_kept`.
3. The job branch got commits after the review, and the reviewed files are on the base branch. The branch must stay. Pinned by `a_branch_with_new_commits_is_kept`.
4. Two projects of one repository both have a job `001`. One must not read the refs of the other. Pinned by `two_projects_keep_their_own_refs`.
5. The driver died after it wrote the refs and before the base branch moved. The job is not merged yet. Pinned by `a_ref_off_the_base_is_not_landed` and `a_crash_before_the_landing_merges_again`.

---

### Task 1: The landed rule

**Files:**
- Modify: `crates/factory-git/src/repo.rs`, `state.rs`, `worktree.rs`; `crates/factory-engine/src/merge.rs` and `cleanup.rs` (callers only)
- Create: `crates/factory-git/tests/landed.rs`
- Test: also `crates/factory-git/tests/merge.rs`, `repo_basics.rs`, `worktree.rs` (the new argument)

**Interfaces:**
- Consumes: `Repo::is_ancestor`, `Repo::same_tree`, `Repo::commit_of`, `Repo::tip`. Git is the concrete `factory_git::Repo`, so there is no port.
- Produces, all on `impl Repo`:

```rust
/// Saves the reviewed head and the base branch commit that holds its files, under hidden refs.
pub fn record_landed(&self, branch: &str, head: &str, landed: &str) -> Result<()>;
/// True when the recorded commit of `branch` is on the base branch and has the tree of `head`.
pub fn landed(&self, branch: &str, head: &str) -> Result<bool>;
pub fn is_merged(&self, branch: &str, base: &str, head: &str) -> Result<Option<String>>;
pub fn base_state(&self, branch: &str, base: &str, head: &str) -> Result<BaseCheck>;
```

- [ ] **Step 1: Read** section 1 and 2 of the spec, `is_merged` and `same_tree` in `repo.rs`, `base_state` in `state.rs`, `remove_worktree` in `worktree.rs`, and `crates/factory-git/tests/common/mod.rs`.

- [ ] **Step 2: Write the failing tests** in `crates/factory-git/tests/landed.rs`. This helper makes the commit a squash would make, without any new function:

```rust
mod common;

use common::*;
use factory_git::{BaseState, GitError};
use git2::Oid;

/// Puts one commit with the files of `head` on main, as a squash does. Returns its sha.
fn squash_by_hand(fx: &Fixture, head: &str) -> String {
    let git = fx.git();
    let tree = git
        .find_commit(Oid::from_str(head).expect("oid"))
        .expect("head")
        .tree()
        .expect("tree");
    let main = git
        .find_commit(Oid::from_str(&fx.main_sha()).expect("oid"))
        .expect("main");
    git.commit(Some("refs/heads/main"), &sig(), &sig(), "squash", &tree, &[&main])
        .expect("commit")
        .to_string()
}

#[test]
fn a_landed_commit_counts_as_merged() {
    let fx = Fixture::new();
    let (base, head) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    let landed = squash_by_hand(&fx, &head);
    let repo = fx.repo();
    assert_eq!(repo.is_merged("factory/001-x", &base, &head).expect("before"), None);
    repo.record_landed("factory/001-x", &head, &landed).expect("record");
    assert!(repo.landed("factory/001-x", &head).expect("landed"));
    assert_eq!(
        repo.is_merged("factory/001-x", &base, &head).expect("merged"),
        Some(landed.clone())
    );
    let check = repo.base_state("factory/001-x", &base, &head).expect("state");
    assert_eq!(check.state, BaseState::Merged);
    let git = fx.git();
    for (name, sha) in [("refs/factory/jobs/001-x", &head), ("refs/factory/landed/001-x", &landed)] {
        let found = git.find_reference(name).expect("ref").target().expect("target");
        assert_eq!(&found.to_string(), sha, "{name}");
    }
    // A later commit on main changes nothing.
    commit_to_branch(&git, "main", &[("later.txt", "l\n")], "later");
    assert!(repo.landed("factory/001-x", &head).expect("later"));
}
```

  The other tests of the file use the same setup:

| Test | Setup | Assert |
|---|---|---|
| `a_ref_off_the_base_is_not_landed` | record the job head itself as landed while main stays at the base | `landed` is `false`, `is_merged` is `None`, the state is `BaseState::Current` |
| `a_new_tree_is_not_landed` | squash and record, then `commit_to_branch(.., "factory/001-x", &[("more.txt", "m\n")], "rework")` gives `new_head` | `landed(branch, &new_head)` is `false` and `is_merged(branch, &base, &new_head)` is `None` |
| `a_missing_ref_is_not_landed` | squash, no record | `landed` is `Ok(false)` |
| `two_projects_keep_their_own_refs` | branches `factory/web/001-x` and `factory/api/001-x` with different files, squash and record only `web` | `refs/factory/landed/web/001-x` exists, `landed("factory/web/001-x", ..)` is `true`, `landed("factory/api/001-x", ..)` is `false` |
| `a_landed_branch_can_be_removed` | `create_worktree` as the tests in `worktree.rs` do, one commit in it, squash and record | `remove_worktree(&wt, false)` is `Ok`, the folder and the branch are gone, `refs/factory/jobs/<name>` still points to the head |
| `a_branch_with_new_commits_is_kept` | the same, then one more commit on the job branch | `expect_err` is `GitError::Refused` with `has commits that are not on main`, the branch exists |

- [ ] **Step 3: Run** `cargo test -j4 -p factory-git --test landed`. Expected: it does not compile, `no method named 'record_landed' found`.

- [ ] **Step 4: Implement.**
  - `repo.rs`: a private `fn job_name(branch: &str) -> &str` drops a leading `factory/` and returns any other name whole. `record_landed` checks that both commits exist, then writes `refs/factory/jobs/<name>` and after it `refs/factory/landed/<name>` with force and the log message `factory: landed`. `landed` returns `Ok(false)` when the ref is not found or its commit is not found, and passes any other git error on.
  - `is_merged` keeps its two refusals and returns the base tip when the head is an ancestor or `landed` is true.
  - `base_state` gives `Merged` in the same two cases, and the rest of its order stays.
  - `remove_worktree`: the refusal `has commits that are not on` is raised only when the tip is no ancestor and `landed(&wt.branch, &tip)` is false.
  - Update the doc comments of the three functions. Pass `&job.branch` in the two `base_state` calls of `try_merge` and in `cleanup_checkout`.
  - Existing tests get the branch name as the first argument. Their assertions do not change.

- [ ] **Step 5: Run** `cargo test -j4 -p factory-git` and `cargo test -j4 -p factory-engine --test merge`. Expected: all pass, with 7 tests in `landed`.

---

### Task 2: The squash

**Files:**
- Modify: `crates/factory-git/src/merge.rs`; `crates/factory-engine/src/merge.rs`, `sync.rs` (one new match arm each)
- Test: `crates/factory-git/tests/merge.rs`, the tests module of `crates/factory-git/src/merge.rs`

**Interfaces:**
- Consumes: `record_landed` of the landed rule, `write_commit`, `restore`, `preflight_main`, `is_ancestor`.
- Produces:

```rust
/// New variant of `MergeOutcome`: the base branch has commits the head does not hold. Nothing was changed.
BaseMoved,

/// Lands the reviewed head of `branch` on the base branch as one commit with the same files.
pub fn merge_squash(&self, branch: &str, head_sha: &str, message: &str) -> Result<MergeOutcome>;

/// Moves `branch_ref` from `ours` to `new`. False when the ref moved meanwhile, and then the
/// checkout is put on the current tip. The caller has `new` checked out.
fn move_base(repo: &Repository, branch_ref: &str, ours: &Commit<'_>, new: &Commit<'_>) -> Result<bool>;
```

- [ ] **Step 1: Read** section 3 of the spec, all of `crates/factory-git/src/merge.rs`, `write_commit` and the use of `reference_matching` in `commits.rs`, and the `merge_no_ff` tests in `crates/factory-git/tests/merge.rs`.

- [ ] **Step 2: Write the failing tests** in `crates/factory-git/tests/merge.rs`:

```rust
#[test]
fn merge_squash_adds_one_commit_with_the_reviewed_tree() {
    let fx = Fixture::new();
    let (base, _) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    let head = commit_to_branch(&fx.git(), "factory/001-x", &[("two.txt", "2\n")], "wip: two").to_string();
    let repo = fx.repo();
    let sha = match repo.merge_squash("factory/001-x", &head, MSG).expect("merge") {
        MergeOutcome::Merged { merge_sha, .. } => merge_sha,
        other => panic!("expected Merged, got {other:?}"),
    };
    assert_eq!(fx.main_sha(), sha);
    let git = fx.git();
    let commit = git.find_commit(git2::Oid::from_str(&sha).expect("oid")).expect("commit");
    assert_eq!(commit.parent_count(), 1);
    assert_eq!(commit.parent_id(0).expect("parent").to_string(), base);
    assert_eq!(commit.message().expect("msg").trim_end(), MSG);
    assert!(repo.same_tree(&sha, &head).expect("tree"));
    assert!(!repo.is_ancestor(&head, &sha).expect("ancestor"));
    assert!(fx.path.join("two.txt").is_file());
    assert!(matches!(repo.preflight_main().expect("pf"), Preflight::Ready { .. }));
    // A merged job stays merged after its branch is deleted.
    git.find_branch("factory/001-x", git2::BranchType::Local).expect("b").delete().expect("del");
    assert_eq!(repo.is_merged("factory/001-x", &base, &head).expect("merged"), Some(sha));
}
```

| Test | Setup | Assert |
|---|---|---|
| `merge_squash_records_both_refs` | one merge | `refs/factory/jobs/001-x` is the head, `refs/factory/landed/001-x` is the merge sha |
| `merge_squash_reports_a_moved_base` | `commit_files` on main after the branch was made | `MergeOutcome::BaseMoved`, main keeps that commit, no file of the job is in the folder |
| `merge_squash_adds_nothing_when_the_files_are_there` | a job with two commits, the second one restoring the first one's change, so its tree is main's tree | `MergeOutcome::UpToDate`, `main_sha` is unchanged, `landed` is `true` |

  Move the existing `merge_no_ff` tests to the new function: `a_signed_merge_into_main_has_a_gpgsig` and `an_unsigned_merge_reports_the_reason` call `merge_squash` and keep their assertions. The refusals become `merge_squash_refuses_when_the_branch_tip_is_not_the_reviewed_head`, `merge_squash_refuses_when_an_untracked_file_would_be_overwritten` and `merge_squash_refuses_a_busy_main_and_keeps_the_local_edit`, with their assertions unchanged. `merge_no_ff_builds_a_two_parent_commit_with_the_fixed_message` and `merge_no_ff_reports_a_conflict_and_leaves_main_untouched` are replaced by the tests above, because a moved base never reaches a conflict here. `tests/base_branch.rs` calls `merge_squash` too, and where it checks parents it expects the one old tip.

  In the tests module of `src/merge.rs`, `a_commit_in_the_window_is_kept` makes a repo with `git2` in a temp folder with `commit.gpgsign` off: a commit `ours` on `main`, a commit object `new` with a file `job.txt` that no ref points to, and then a commit `theirs` on `main` with a file `person.txt`. It checks the tree of `new` out with force, calls `move_base(&repo, "refs/heads/main", &ours, &new)`, and asserts `false`, `main` at `theirs`, `person.txt` in the folder, no `job.txt`, and no entry in `repo.statuses(None)`.

- [ ] **Step 3: Run** `cargo test -j4 -p factory-git`. Expected: it does not compile, `no method named 'merge_squash' found`.

- [ ] **Step 4: Implement** the eight steps of section 3 in their order. The refusal texts for the tip and the busy checkout are the ones `merge_no_ff` has. `move_base` uses `reference_matching` with the expected tip and the log message `factory: merge`. On `ErrorCode::Modified` it reads the current tip of `branch_ref`, calls `restore` with it and returns `false`, which `merge_squash` turns into `BaseMoved`. Any other error restores `ours` and is returned. Update the doc comment of `MergeOutcome::Merged`, which now covers a job commit as well as a sync merge.

  `merge_no_ff` stays for this task, because `try_merge` still calls it. In `try_merge` the new outcome does `continue`. In `sync.rs` it parks with `sync refused: the base branch moved`.

- [ ] **Step 5: Run** `cargo test -j4 -p factory-git` and `cargo check -j4 -p factory-engine`. Expected: all pass. A warning about dead code is not expected, because `merge_no_ff` is public.

---

### Task 3: The merge step and the docs

**Files:**
- Modify: `crates/factory-engine/src/merge.rs`, `crates/factory-git/src/merge.rs` (remove `merge_no_ff`), `docs/reference/software-factory.md`, `docs/guides/getting-started.md`, `docs/guides/factory-user-guide.md`, `CLAUDE.md`, `journeybook/src/data/journeys-d-e.ts`
- Test: `crates/factory-engine/tests/merge.rs`, `cleanup_on_merge.rs`, `costs.rs`, `runloop.rs`, `notion_source.rs`, `crates/factory-cli/tests/support/mod.rs`, `crates/factory-cli/tests/e2e.rs`

**Interfaces:**
- Consumes: `merge_squash`, `MergeOutcome::BaseMoved`, `record_landed`, `same_tree`, `write_step_ledger`. The merge step calls the concrete `factory_git::Repo`; the tests use the fake `AgentRunner` of `tests/common/mod.rs`.
- Produces: no new public function.

- [ ] **Step 1: Read** section 4 and the edge case table of the spec, `try_merge` and `finish_merge` in `crates/factory-engine/src/merge.rs`, and the fixtures `approved_job`, `approved_job_with_cleanup`, `record_head` and `merge_by_hand` in `crates/factory-engine/tests/common/mod.rs`.

- [ ] **Step 2: Write the failing tests** in `crates/factory-engine/tests/merge.rs`. A helper puts the job's files on main as a squash merge by hand does:

```rust
/// Puts the files of the job head on main as one commit without its history, as a person would.
fn squash_by_hand(fx: &common::MergeFixture) -> String {
    common::commit_file(&fx.main, "docs/hello.txt", "hello\n")
}

#[test]
fn files_already_on_the_base_end_as_merged() {
    let fx = common::approved_job();
    let sha = squash_by_hand(&fx);
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert_eq!(r, MergeResult::Merged(sha.clone()));
    assert_eq!(common::main_tip(&fx.main), sha);
    let job = fx.driver.job(&fx.id).expect("job");
    assert_eq!(job.stage, factory_core::Stage::Merged);
    assert_eq!(job.syncs, 0);
    assert!(
        fx.ledger()
            .contains("the files of this job were already on main, no commit added"),
        "{}",
        fx.ledger()
    );
    assert!(fx.driver.repo().landed(&job.branch, &fx.head).expect("landed"));
}
```

| Test | Setup | Assert |
|---|---|---|
| `a_job_lands_as_one_commit_without_wip_commits` | `approved_job`, one more commit `wip: fix round 2` in `worktree_of`, recorded with `record_head` | one commit more on main, its parent is the old tip, its tree is the tree of the new head, no subject reachable from main starts with `wip:`, the message starts with `feat: say hello` |
| `a_crash_after_the_landing_adds_no_second_commit` | `merge_squash` called straight on `fx.driver.repo()`, the board left at `approve` | `merge_stage` gives `Merged` with that sha, and main did not move |
| `a_crash_before_the_landing_merges_again` | `record_landed` with the job head as the landed commit, main not moved | `merge_stage` adds one commit, and `refs/factory/landed/001-hello` points to it |
| `a_hand_squash_with_newer_commits_syncs_and_ends_as_merged` | `squash_by_hand`, then `commit_file` of `later.md` on main | `Merged`, main is still at the later commit, `syncs` is 1 |
| `a_deleted_branch_after_a_hand_squash_ends_as_merged` | `squash_by_hand`, then the worktree and the branch removed with `remove_worktree(.., true)` | `Merged` with the squash sha |
| `a_rework_after_a_landing_lands_again` | `merge_squash` on the repo, then a new file committed in the worktree and recorded with `record_head` | `Merged`, main holds both commits and the new file |

  In `cleanup_on_merge.rs`, `the_cleanup_after_a_squash_removes_the_branch_and_keeps_the_refs` merges `approved_job_with_cleanup` and asserts that the branch and the folder are gone, `cleaned` is `true`, and `refs/factory/jobs/001-hello` points to the head. In `costs.rs`, `a_squashed_job_keeps_its_diff_counts` merges the same fixture and asserts that the record `gather_costs` gives for job `001` has 1 changed file.

  Tests that look for two parents change as follows. `merges_the_reviewed_head_with_the_driver_message` checks `parent_count` 1, the old tip as the parent, and the tree of `fx.head`. `runloop.rs` and `notion_source.rs` find the job commits by `Factory-Job:` in the message instead of two parents. In `factory-cli/tests/support/mod.rs`, `merges_on_main` counts the commits with a line that starts with `Factory-Job:`, and `second_parent_of_last_merge` becomes `reviewed_head_of(&self, name: &str)`, which reads `refs/factory/jobs/<name>`; its two callers in `e2e.rs` pass the job's branch name without `factory/`.

- [ ] **Step 3: Run** `cargo test -j4 -p factory-engine --test merge`. Expected: the new tests fail. `files_already_on_the_base_end_as_merged` returns another sha, and `a_job_lands_as_one_commit_without_wip_commits` finds the `wip:` commit.

- [ ] **Step 4: Implement** in `try_merge`:
  - One private helper, `fn already_there(driver: &Driver, job: &Job, id: &str, head: &str, base_sha: &str) -> Result<Step, EngineError>`, calls `record_landed` with `base_sha`, writes the ledger line `the files of this job were already on <base>, no commit added` through `write_step_ledger`, and returns `Step::Merged(base_sha, None)`.
  - After the match on the first `base_state`, and before the branch tip is read, call it when `same_tree(&check.main_sha, &head)` is true.
  - Replace `merge_no_ff` by `merge_squash`, also as the `git_op` name. `UpToDate` calls the helper with `again.main_sha`. `BaseMoved` continues the loop.
  - Remove `merge_no_ff` from `factory-git`, and every comment that names it.

- [ ] **Step 5: Run** `cargo test -j4 -p factory-git`, `cargo test -j4 -p factory-engine` and `cargo test -j4 -p factory-cli`. Expected: all pass.

- [ ] **Step 6: Update the docs.** Search `docs/reference`, `docs/guides`, `CLAUDE.md` and `journeybook/src/data/journeys-d-e.ts` for `no-ff`, `merge commit`, `second parent` and `nothing to merge`, and say what is true now:
  - A job lands as one commit with the reviewed files. The `wip:` commits stay on the job branch and under `refs/factory/jobs/<name>`, and `git log <base>..refs/factory/jobs/<name>` shows them. `git log --all` shows them too, and `git push --mirror` sends them.
  - A crash after the landing is found through `refs/factory/landed/<name>`, whose commit must be on the base branch and have the files of the head.
  - A job whose files are already on the base branch ends as merged with no commit and one ledger line. The park text `nothing to merge, head already in <main>` is gone.
  - In the test walk at the end of `software-factory.md`, check the one parent with `git log -1 --format=%P` and the reviewed sha with `git rev-parse refs/factory/jobs/<name>`.
  - In `CLAUDE.md` the `factory-git` line says `squash merge` instead of `no-ff merge`.
  - Text about sync merges stays, because a sync still makes a merge commit on the job branch.

- [ ] **Step 7: Run** `cargo test -j4 -p factory-cli --test agent_lint` and `bun run --cwd journeybook typecheck`. Expected: both pass. When `journeybook/node_modules` is missing, run `bun install --cwd journeybook --frozen-lockfile` first.

Next plan: none
