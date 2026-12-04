# Proper commit messages on the job branch

Date: 2026-12-04. Status: approved by the owner.

## Goal

The driver commits each task, fix round and whole-plan build once, with a final Conventional Commits message built from the builder's note, so no `wip:` commit reaches the base branch history.

## Intent

`git log main` shows `wip: task N <title>` and `wip: fix round N` commits next to the clean no-ff merge commit. They are noise. The reader of the log wants every commit to say what it carries and why, in the shape the `1-git-commit` skill produces.

The driver already has the text it needs. The builder ends its reply with a commit note, and the driver saves it as `commit-notes/task-<N>.md`, `round-<R>.md` or `build.md` right after it makes the snapshot commit (`build.rs:314`, `build.rs:813`). So the driver can commit once, with the final message, instead of committing `wip:` and keeping the text for the merge message.

## Goals

- Every snapshot commit on the job branch has a Conventional Commits subject, a body of bullets and footers. No `wip:` commit is made any more.
- No history is rewritten. The reviewed sha is the sha that merges, so the merge rules in `software-factory.md` ("never rewrites history", tip equals reviewed head) stay true.
- No agent runs to write messages. The old committer and message agents were removed for their token cost (13% of job tokens, `2026-11-19-driver-commit-messages-design.md`), and this change does not bring them back.

## Non-goals

- No squash and no `--first-parent` helper. `main` keeps the no-ff merge and its history.
- No change to the merge message layout, to the sync message, to review, to the fix-round floor (`prev_head`) or to `rework`. None of them reads a commit subject.
- No rewrite of `wip:` commits that already exist on `main` or on jobs started by an older driver.

## Approaches

| Approach | Verdict |
|---|---|
| A. Rewrite the branch into proper commits at merge time, under the merge lock | Rejected. It needs a git rewrite routine, tree-equality in place of sha-equality at merge, a board field and crash recovery between the ref move and the board write, and it makes "never rewrites history" an exception. |
| B. Write the proper message when the snapshot is made (chosen) | Same result on `main`, no invariant changes, much smaller. |
| C. Squash merge, or tell people to use `git log --first-parent` | Rejected by the owner (no squash). |
| D. Run an agent with the `1-git-commit` skill per job | Rejected. It is the committer agent that was removed for cost. |

The owner first approved A, then chose B after seeing that the note exists when the snapshot is made.

## Design

### 1. Order of steps in a snapshot

Today: stage, commit `wip:`, read the note, save the note. New order:

1. Stage the builder's work (`stage_all`). If nothing is staged the result is `Snapshot::Nothing`, as today, and no note is saved.
2. Parse and check the builder's note. A missing or refused note becomes `fallback_note(<task title>, <staged paths>)` with one ledger line, as `save_commit_note` does now. The fallback now reads the staged paths, because the commit does not exist yet.
3. Save the note file as today.
4. Build the commit message (below) and commit it with `commit_staged`. Signing stays as it is.

`save_commit_note` returns the note it saved, so the caller does not parse twice. The three call sites are the whole-plan build, a fix round and a task.

### 2. The commit message

```
<type>(<scope>): <note subject>

<note body: the checked bullets, wrapped at 72>

Relates to: #N          (only when the job has issues)
Factory-Job: <id>
Factory-Step: <step>
```

- `type` and `scope` come from the same place as the merge subject: the plan's `**Commit:**` line, else a `feat` with no scope from the plan title. A fix round or a rework round uses `fix` with the same scope. A task commit uses the line's type.
- The note subject has its first letter lowercased unless its second letter is also uppercase, and is cut at a word boundary if the whole subject would pass 72 characters.
- The message goes through `validate_message`. If it fails, the driver uses `fallback_note` for the text, notes the refusal in the ledger, and still commits. A message problem never fails the stage.
- `Relates to` and never `Fixes`: only the merge commit of the last plan closes an issue. The footer table in `software-factory.md` changes accordingly.
- `Factory-Step` is `task <N>`, `fix round <R>` or `build`. It marks the driver's snapshot commits, replacing the `wip:` prefix as the marker.

### 3. Code that read the `wip:` prefix

| Place | Change |
|---|---|
| `jobmsg.rs` `wip_task` and the `legacy` filter | Treat a commit that has a `Factory-Step:` footer as a snapshot, like a `wip:` one. Without this, the new commits would be listed again as "Changes" bullets in the merge message. Keep the `wip:` handling for older jobs. |
| `build.rs` `batch_already_committed` | Same: a `Factory-Step` footer counts as a snapshot. This path is only for batches of older jobs. |
| `build.rs` `snapshot_subject` | Removed. |
| Prompts that list earlier commit subjects | No code change. They now show real subjects. |

### 4. Docs and tests

- `docs/reference/software-factory.md`: the Snapshots bullet (line 94), the merge subject paragraph (line 113), the footer table (line 127) and the sentence about `wip:` snapshots in the Builder section (line 447).
- Tests in `factory-engine/tests/build_checks.rs` that assert `wip:` subjects (lines near 451, 672-736, 1081-1184) assert the new subjects and footers instead.
- New tests: a three-task job makes three Conventional commits with `Factory-Job` and `Factory-Step`; a fix round gives `fix(<scope>): ...`; a missing note uses the fallback and still commits a valid message; the merge message of that job has no duplicate "Changes" section; a job with a branch of old `wip:` commits still merges as before.

## Testing

- `factory-core` (`commitmsg.rs` tests): the message layout with type, scope, body and footers; the fix round type; no issues means no `Relates to`; an uppercase second letter keeps the first letter; the 72 character cut at a word boundary; `type_scope_of`; `is_snapshot_message`. Run `cargo test -j4 -p factory-core`.
- `factory-engine` (`tests/build_checks.rs`): whole-plan, three-task and fix-round commits carry the note subject and the footers; scope from the plan `**Commit:**` line; a missing note and a bad note still commit; a fix round that changes nothing makes no commit and no note. Run `cargo test -j4 -p factory-engine --test build_checks`.
- Merge message: new snapshots give no `Changes` section, and old `wip:` commits mixed with new ones are each listed once. Run `cargo test -j4 -p factory-engine`.
- Whole set: `cargo check -j4` and `cargo test -j4 -p factory-cli --test agent_lint --test no_hardcoded_paths`.

## Constraints

- Follow the crate rules in `CLAUDE.md`: git only through `factory_git::Repo`, paths only through `Layout`, `-j4`, no `--workspace`.
- Board JSON is unchanged, so `dashboard/` is unaffected.
- Signed commits keep working: the new commits go through the same `commit_staged` path as the `wip:` ones.

## Left to the builder

- The exact wording of the new ledger lines.
- How to lowercase the note subject (one small helper in `factory-core`).
- Whether the type and scope parse lives next to `check_job_subject` in `commitmsg.rs` or in `tasks.rs`.

## Acceptance criteria

- No `wip:` commit is made by a new build, fix round or task.
- Each snapshot commit has a valid Conventional Commits subject of at most 72 characters, the note body, and the footers `Relates to: #N` (only with issues), `Factory-Job: <id>` and `Factory-Step: <step>`, in that order.
- Task and build commits use the type and scope of the plan's `**Commit:**` line, else `feat` with no scope. A fix or rework round uses `fix` with the same scope.
- A missing or refused note, or a message that fails validation, still produces a commit and one ledger line.
- A fix round or task that changes nothing makes no commit and saves no note.
- The merge message lists each snapshot once, also for a branch that holds old `wip:` commits and new commits together.
- The reviewed sha is the merged sha, and review, the fix-round floor and `rework` behave as before.
- `software-factory.md` describes the new commits and footers.

## Out of scope

- A squash, a `--first-parent` helper, and a rewrite of `wip:` commits that already exist.

## Decisions

- How should `main` lose the `wip:` noise? Options: squash, rewrite at merge, proper message at snapshot time. Chosen: proper message at snapshot time, no rewrite. Decided by: user
- Should the messages come from an agent with the `1-git-commit` skill? Options: an agent per job, the driver from the builder note. Chosen: the driver from the note, to keep the token saving. Decided by: user
- What happens to fix-round commits? Options: own `fix(...)` commit, fold into the task. Chosen: own commit. Decided by: user
- First letter of the note subject is lowercased unless the second letter is uppercase. Decided by: call
- A subject over 72 characters is cut at a word boundary. Decided by: call
- A failed message validation falls back to the fallback note and still commits. Decided by: call
