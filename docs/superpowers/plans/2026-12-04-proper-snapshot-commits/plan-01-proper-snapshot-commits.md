# Proper snapshot commits Implementation Plan

> **Spec:** docs/superpowers/specs/2026-12-04-proper-snapshot-commits-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Commit:** feat(engine): commit snapshots with final messages

**Goal:** The driver commits each task, fix round and whole-plan build once, with a final Conventional Commits message, instead of a `wip:` commit.

**Architecture:** `factory-core` gets a pure function that builds the message from a checked commit note. In `build.rs` the snapshot step stages, saves the note, builds the message and then commits, so the note exists before the commit. `jobmsg.rs` and the old-batch check treat a commit with a `Factory-Step:` footer as a snapshot, as they treat `wip:` today.

**Tech Stack:** Rust, git2 through `factory_git::Repo`, cargo with `-j4`.

## Global Constraints

- Run cargo from the repo root with `-j4`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- Git only through `factory_git::Repo`; paths only through `Layout`.
- Board JSON is unchanged. No new board field.
- No `wip:` commit is made any more. Commits of older jobs that carry `wip:` keep working.
- Subject: `<type>(<scope>): <description>`, at most 72 characters (`MAX_SUBJECT_CHARS`), no trailing period. Task and build commits use the type of the plan's `**Commit:**` line, else `feat` with no scope. A fix or rework round uses `fix` with the same scope.
- Footers, in this order: `Relates to: #N` (only with issues, never `Fixes`), `Factory-Job: <id>`, `Factory-Step: <step>`. `<step>` is `task <N>`, `fix round <R>` or `build`.
- A message problem never fails a stage: use the fallback and write one ledger line.
- Code comments are short full sentences ending with a period. No emojis.

## Review Focus

1. A note subject of 50 characters with a long scope: the subject is cut at a word boundary to 72 characters in all, with no trailing period. Pinned by `a_long_subject_is_cut_to_72_characters_at_a_word_boundary` (Task 1).
2. A note subject whose second letter is uppercase (`API gateway routes`): the first letter stays. Pinned by `an_uppercase_second_letter_keeps_the_first_letter` (Task 1).
3. A job with no `**Commit:**` line and no issues: type `feat`, no scope, no `Relates to` line. Pinned by `a_snapshot_with_no_issues_has_no_relates_to_line` (Task 1).
4. A fix round that changed nothing: no commit and no note, as today. Pinned by `a_fix_round_that_changes_nothing_makes_no_commit_and_no_note` (Task 2).
5. A job branch with old `wip:` commits and new commits together: the merge message lists each snapshot once. Pinned by `old_wip_commits_and_new_snapshots_merge_with_each_listed_once` (Task 3).

---

### Task 1: The snapshot message in factory-core

**Files:**
- Modify: `crates/factory-core/src/commitmsg.rs` (add the items below next to `fallback_note`, tests in its existing `mod tests`)
- Modify: `crates/factory-core/src/lib.rs:88` (re-export the new items)

**Interfaces:**
- Consumes: `CommitNote`, `validate_message`, `append_footers`, `issue_footer`, `cut_text` (private, same file), `MAX_SUBJECT_CHARS`.
- Produces:
  - `pub enum SnapshotStep { Build, Task(u32), FixRound(u32) }` with `fn label(&self) -> String` returning `build`, `task 3`, `fix round 2`.
  - `pub struct TypeScope { pub kind: String, pub scope: Option<String> }` with `Default` giving `feat` and no scope.
  - `pub fn type_scope_of(subject: &str) -> TypeScope`: reads a validated job subject such as `feat(retry): add a thing` and returns `feat`, `Some("retry")`. A subject that does not parse gives `TypeScope::default()`.
  - `pub fn snapshot_message(step: SnapshotStep, ts: &TypeScope, note: &CommitNote, issues: &[u32], job_id: &str) -> Result<String, String>`: the full message, or the `validate_message` reason.
  - `pub fn is_snapshot_message(message: &str) -> bool`: true when a line starts with `Factory-Step: `.

- [ ] **Step 1: Write the failing tests** in `commitmsg.rs` `mod tests`:
  - `a_task_snapshot_message_has_type_scope_body_and_footers`: note subject `Add the retry endpoint`, body `- Add POST /retry`, `TypeScope { kind: "feat", scope: Some("retry") }`, issues `[142]`, job `042`, `SnapshotStep::Task(3)`. Assert the message equals `feat(retry): add the retry endpoint\n\n- Add POST /retry\n\nRelates to: #142\nFactory-Job: 042\nFactory-Step: task 3`.
  - `a_fix_round_snapshot_uses_fix_and_the_same_scope`: `FixRound(2)` with the same scope gives a subject starting `fix(retry): ` and a last line `Factory-Step: fix round 2`.
  - `a_snapshot_with_no_issues_has_no_relates_to_line`: issues `[]`, type scope default, `Build`; the message has `Factory-Job: 042` and `Factory-Step: build`, no `Relates to`, and the subject starts `feat: `.
  - `an_uppercase_second_letter_keeps_the_first_letter`: subject `API gateway routes` gives `feat: API gateway routes`.
  - `a_long_subject_is_cut_to_72_characters_at_a_word_boundary`: scope `longscopename`, type `refactor`, a 50-character note subject; assert the first line is at most 72 characters, has no trailing period, and ends on a whole word of the note subject.
  - `type_scope_of_reads_a_job_subject`: `feat(retry): x` gives `feat`, `Some("retry")`; `docs: x` gives `docs`, `None`; `not a subject` gives the default.
  - `is_snapshot_message_looks_for_the_step_footer`: true for a message with `Factory-Step: task 1`; false for `wip: task 1 a` and for a merge message with only `Factory-Job: 001`.

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -j4 -p factory-core snapshot`
Expected: FAIL to compile, the items are not defined.

- [ ] **Step 3: Implement the items** in `commitmsg.rs` with the signatures above. The description is the note subject with its first character lowercased unless the second character is also uppercase, then `cut_text` to `MAX_SUBJECT_CHARS` minus the length of `<type>(<scope>): `. The body is `note.body`. Build the footer list as `issue_footer("Relates to", issues)` then the two fixed lines, and join them with `append_footers`. Return `validate_message(&message).map(|()| message)`. Re-export from `lib.rs`.

- [ ] **Step 4: Run them to see them pass**

Run: `cargo test -j4 -p factory-core snapshot`
Expected: PASS, then `cargo test -j4 -p factory-core` PASS.


---

### Task 2: Commit once, with the final message, in build.rs

**Files:**
- Modify: `crates/factory-engine/src/build.rs` (`snapshot`, `snapshot_subject`, the three call sites at about lines 259, 314 and 788-813)
- Modify: `crates/factory-engine/src/notes.rs` (`save_commit_note` returns the note)
- Modify: `crates/factory-engine/src/jobmsg.rs` (add `plan_type_scope`)
- Modify: `crates/factory-engine/src/ports.rs:94,143` and `crates/factory-engine/src/probe.rs:58` (`JobView` gets `issues`)
- Test: `crates/factory-engine/tests/build_checks.rs`

**Interfaces:**
- Consumes: Task 1 items `SnapshotStep`, `TypeScope`, `type_scope_of`, `snapshot_message`; `parse_commit_note`, `check_note`, `fallback_note`; `Repo::stage_all`, `Repo::commit_staged`.
- Produces:
  - `Engine::save_commit_note(...) -> Result<CommitNote, EngineError>`: same arguments, now returns the note it saved (checked, or the fallback).
  - `Engine::plan_type_scope(&self) -> TypeScope` in `jobmsg.rs`: reads `self.plan_file`; takes `header_commit_line` when `check_job_subject` accepts it, else `title_subject` of the plan heading, else the default; then `type_scope_of`. It writes no ledger line.
  - `JobView.issues: Vec<u32>`, filled from the board job in `ports.rs`, empty in `probe.rs`.
  - `struct SnapshotRequest<'a> { step: SnapshotStep, place: &'a str, tip_before: &'a str, reply: &'a str, note_file: &'a str, label: &'a str, fallback_title: &'a str, issues: &'a [u32] }` and `fn snapshot(&self, wt: &Worktree, req: &SnapshotRequest<'_>) -> Result<Snapshot, EngineError>`.

- [ ] **Step 1: Update and add tests** in `build_checks.rs`:
  - Change `a_whole_plan_build_makes_one_wip_snapshot` (rename `a_whole_plan_build_makes_one_snapshot_with_its_note_subject`): builder reply from `note_effect(.., "Build the whole plan")`; assert `commits[0].subject == "feat: build the whole plan"` and the message ends with `Factory-Job: 001\nFactory-Step: build`.
  - Change `a_fix_round_snapshot_sits_above_the_reviewed_head` and `a_fix_round_without_a_session_is_still_a_fix_round`: use a note for the round and assert the subject starts `fix: ` and the message contains `Factory-Step: fix round 2`.
  - Change `a_three_task_plan_keeps_three_snapshots_and_runs_no_committer`: use `note_effect` for the three tasks and assert the three subjects are `feat: <lowercased note subject>`, each message contains `Factory-Step: task <N>`, and the prompt of task 3 names the second commit's real subject.
  - Change the assertions at about lines 451 and 1081 and the one-task test near 1184 the same way.
  - New `a_task_commit_takes_type_and_scope_from_the_plan_commit_line`: write a plan whose header has `**Commit:** feat(retry): add a retry endpoint`; assert the task subject starts `feat(retry): `.
  - New `a_task_without_a_note_commits_the_fallback_message`: `change_effect` only; assert the subject is `feat: first thing`, the body lists `- a.txt`, and the ledger contains `commit note for task 1: missing, fallback used`.
  - New `a_note_that_makes_a_bad_subject_still_commits`: a note subject ending with a period; assert the commit exists, the ledger names the refusal, and the subject passes `validate_message`.
  - New `a_fix_round_that_changes_nothing_makes_no_commit_and_no_note`: keep the existing nothing-changed fix-round behavior and assert no `round-2.md` file.

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -j4 -p factory-engine --test build_checks`
Expected: FAIL on the new subjects.

- [ ] **Step 3: Implement.** (a) `save_commit_note` returns the saved `CommitNote`. (b) Add `plan_type_scope` and `JobView.issues`. (c) Rewrite `snapshot` so it runs: head-on-branch check as today; `stage_all`; return `Snapshot::Nothing` when empty, with no note saved; call `save_commit_note(req.note_file, req.label, req.reply, req.fallback_title, &staged)`; build the message with `snapshot_message(req.step, &ts, &note, req.issues, &self.job_id)`, where `ts` is `plan_type_scope()` for `Build` and `Task` and the same scope with kind `fix` for `FixRound`; on `Err(why)` write one ledger line `commit message for <label>: <why>, fallback used` and build it again from `fallback_note(req.fallback_title, &staged)`; if that also fails, use `chore(factory): snapshot <step label>` plus the three footers; then `commit_staged`. (d) Delete `snapshot_subject`, the `("wip: ...")` subject pair near line 252, and the `save_commit_note` calls and `changed_paths` lookups after the commits at about lines 314 and 813. (e) Pass a `SnapshotRequest` at both call sites, with `reply` set to `run.result_text`.

- [ ] **Step 4: Run to see them pass**

Run: `cargo test -j4 -p factory-engine --test build_checks`
Expected: PASS. Then `cargo test -j4 -p factory-engine` and `cargo test -j4 -p factory-cli --test e2e` PASS.


---

### Task 3: Old and new snapshots in the merge message, and the docs

**Files:**
- Modify: `crates/factory-engine/src/jobmsg.rs` (`wip_task` use and the `legacy` filter, about lines 82-100)
- Modify: `crates/factory-engine/src/build.rs:923-940` (`batch_already_committed`)
- Modify: `docs/reference/software-factory.md` lines 94, 113, 127 and 447
- Test: `crates/factory-engine/tests/` (the file that tests `job_message`; find it with `grep -ln job_message crates/factory-engine/tests/*.rs`)

**Interfaces:**
- Consumes: `is_snapshot_message(&str) -> bool` from Task 1; `CommitInfo.message`.
- Produces: no new public items.

- [ ] **Step 1: Write the failing tests:**
  - `a_branch_of_new_snapshots_gives_no_changes_section`: three task commits made through the build stage with notes; the merge message has one section per task and no `Changes` section.
  - `old_wip_commits_and_new_snapshots_merge_with_each_listed_once`: a branch with a hand-made `wip: task 1 old thing` commit, then one new snapshot for task 2; the merge message lists task 1 from its `wip:` title and task 2 from its note, and no `Changes` section.
  - `a_snapshot_with_the_step_footer_counts_as_already_committed`: an old-batch recovery case where the tip holds real commits with a `Factory-Step:` footer but the tree differs from the snapshot; `batch_already_committed` returns false, like a `wip:` commit does.

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -j4 -p factory-engine a_branch_of_new_snapshots old_wip_commits`
Expected: FAIL, new commits appear under `Changes`.

- [ ] **Step 3: Implement.** In `jobmsg.rs`, the `legacy` filter also drops commits where `is_snapshot_message(&c.message)`; keep the `wip:` and sync filters. This needs the commit messages, so keep `CommitInfo` values and build `subjects` from them. In `batch_already_committed`, the `any(...)` check also matches `is_snapshot_message(&c.message)`. Docs: line 94 describes one commit per task, fix round and plan build, with the subject, body and footer layout, no `wip:`; line 113 says a job from an older version takes its sections from the subjects of its commits that are neither `wip:` nor driver snapshots; the footer table row at line 127 becomes `snapshot commits on the job branch | Relates to: #N, Factory-Job, Factory-Step`; line 447 says the builder leaves the commit to the driver, which commits the snapshot with the note's message.

- [ ] **Step 4: Run to see them pass, then the whole check set**

Run: `cargo test -j4 -p factory-engine` then `cargo check -j4` then `cargo test -j4 -p factory-cli --test agent_lint --test no_hardcoded_paths`
Expected: PASS everywhere.

Next plan: none
