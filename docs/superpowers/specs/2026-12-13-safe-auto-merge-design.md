# Safe auto-merge

## Goal

A green gate strip means the merge is safe without rereading the code.

## Why

An audit of the 18 gates on 2026-12-13 found 8 sound, 9 weak and 1 broken. The owner chose to fix
the four problems that let unsafe code reach `main`:

1. **Review skips code.** `finish_build` stores the previous round's head as `prev_head`, whether or
   not a reviewer saw it (`crates/factory-engine/src/build.rs:1013`), and the next review starts
   there (`review.rs:73`). After a round with failed checks, the review sees only the next fix.
   Nine merged jobs had this gap, six of them merged automatically. In job 105 the reviewers saw 25
   of 1,245 lines.
2. **The factory's own gate code is not risky.** Job 120 changed the builder permission rules and
   merged by itself, with `risk: pass, normal`.
3. **Dependent crates are not tested.** rocket-factory's own `[[settings.checks]]` replaces the rust
   preset's rules and leaves out `cargo test -j4 -p {dependents}`.
4. **Approve overrides failed checks without a word.** `approve_refusal`
   (`crates/factory-core/src/board.rs:403`) never looks at why the job stopped, and the card shows a
   normal Approve button.

## Non-goals

- The other weak gates: `no-tests` matching, partial `format` and `lint` passes, shorter gate
  details, `machine`, `spec-check`, `builder`, `builder-guard`, `diff-cap` and `final-gate` reuse.
  They become GitHub issues.
- Rocket and rocketvault settings. Their missing dependents, risk and reviewer settings become issues.
- Turning `gate_record` on for other projects.
- Reviewing the nine merged jobs again.

It is a failure if every fix round pays for a full review again, or if a job can no longer be merged
by hand when the owner decides to.

## Approaches

| Part | Considered | Trade-off | Chosen |
|---|---|---|---|
| Review range | Remember the last reviewed commit | One new board field, covers every path | **Yes, owner** |
| | Always review the whole job | Simplest, every fix round pays for a full review | No |
| | Whole review only after failed checks | Smallest change, easy to miss a case | No |
| Risk list | `.factory/override.toml` in the repo | Versioned, can only add, and is itself risky | **Yes, owner** |
| | The local `project.toml` | Not versioned or shared | No |
| Dependents | The same override file | One place for both rules | **Yes, owner** |
| Approve over failed checks | Refuse unless a reason is given | The owner can still merge over a flaky test | **Yes, owner** |
| | Always refuse | One flaky test blocks a good job until a rework | No |

## Design

### 1. Review covers everything

Add `reviewed_head: Option<String>` to the board job, optional and left out when empty.

**Set it** when a review ends with a counted verdict, `approve` or `changes`, for all its roles. This
holds for a round review, a sync review and a rebase review. It gets the head that was reviewed. A
`missing` verdict leaves it alone.

**Start the review** at:

| Case | Start |
|---|---|
| `reviewed_head` is set, is an ancestor of the head and is not the head | `reviewed_head` |
| Not set, not an ancestor, or equal to the head | The merge base with the base branch |
| The builder changed nothing this round | The merge base, as today |

**Clear it** wherever the code clears `prev_head` today: a requested whole-branch sync
(`sync.rs:114`) and a re-cut branch (`series_guard.rs:141`).

`prev_head` stays on the board and is still written, but the review no longer reads it. A job that
is in flight during the upgrade has no `reviewed_head`, so its next review covers the whole job.

Example: round 1 fails its checks, round 2 passes. The review covers both rounds. If it asks for
changes, round 3 reviews only the new fix, as today.

The `review` gate detail adds the coverage before the file name when the verdict counted:
`code APPROVE, security APPROVE, all 1245 lines reviewed, review-code-r2.md`. The number is the
changed lines of the whole job, the same number `diff-cap` shows. The ledger gets the
range on its own line, `review range round 2: <from7>..<to7>`, because the park card parses the review
line.

The reviewer prompt says "Review this round's diff". When the range starts before the previous
round's head, it says "Review the changes since the last review" instead.

### 2. Safety code waits for the owner

Add `.factory/override.toml` to the repo. Override files only add to a project's settings, and
`.factory/**` is already risky. The risk paths:

- `crates/factory-engine/src/`: `permissions.rs`, `decide.rs`, `review.rs`, `checks_stage.rs`,
  `merge.rs`, `sync.rs`, `cargo_risk.rs`, `combine.rs`, `build.rs`, `scope.rs`, `spec_check.rs`,
  `setup.rs`, `series_guard.rs`, `tipfiles.rs`, `runloop.rs`, `retry.rs`, `specs.rs`, `agents_file.rs`,
  `park.rs`
- `crates/factory-core/src/`: `risk.rs`, `verdict.rs`, `gate.rs`, `cargo_lock.rs`,
  `config.rs`, `resolve.rs`, `board.rs`, `budget.rs`, `preset.rs`
- `crates/factory-core/presets/**`, the preset settings and agent prompts
- `crates/factory-core/assets/**`, the interview command and the agent tool maps
- `crates/factory-checks/src/`: `plan.rs`, `run.rs`, `workspace.rs`
- `crates/factory-git/src/`: `merge.rs`, `sign.rs`, `diff.rs`, `repo.rs`
- `crates/factory-supervisor/src/`: `admit.rs`, `queue.rs`, `request.rs`, `token.rs`, `api/write.rs`
- `crates/factory-agent/src/`: `claude.rs`, `spec.rs`
- `crates/factory-cli/src/commands.rs`
- `scripts/install.sh`, `scripts/release.sh`

The first list, without the check, merge, approve request and agent launch files of the other crates, would
have stopped 64 of the 112 merged jobs, and 17 of the last 30. One of
those 30 waited for a human before. The owner chose the large list over two smaller ones, which would
have stopped 7 and 14 of the last 30. `build.rs` and `board.rs` were added after that choice, because they
hold the review range and the approve rule. They add one job to the last 30.
The spec review then asked for the other crates. With their ten files, the assets and the new-file test below,
23 of the last 30 jobs would have stopped. The owner chose that. Sorting every file then showed 15 more
that decide a gate result, or what the gates and reviewers see. They add no job to the last 30.

A test in `factory-core` loads the file through the normal resolver and fails when a listed path
matches no file in the repo, so a rename cannot drop a file from the list.

New files fail closed. A second test finds every file under `crates/*/`, of any type, except `crates/*/tests/**`.
It fails when a file is neither risky by the resolved settings, the preset's paths included, nor on an
explicit "not risky" list. That list is a
constant in the tests module of `resolve.rs`. Both lists live in risky files, so a job that adds a
file must edit one of them or is already risky, and then waits for the owner.

The dashboard is not on the list. It holds no approve rule: it sends requests to the API, and the
supervisor and the driver check them.

### 3. Dependent crates are tested

The same file adds one check rule:

```toml
[[checks]]
paths = ["crates/*/**"]
commands = ["cargo test -j4 -p {dependents}"]
```

The existing rules stay. `{dependents}` covers direct dependents, at most 6 (`dependents_cap`).
`factory-core` has the most, with 5. A command that another rule already planned runs once.

Remove the wrong comment in the reference docs if one repeats it. The comment in the owner's
`project.toml` says the preset's "two rules come first" and is not part of the repo.

### 4. Approve over failed checks needs a reason

Three park kinds stop a plain approve. `--without-review` does not change that.

| Park kind | Plain approve | `--override "<reason>"` |
|---|---|---|
| `checks-failed` | Refused, the text names rework and `--override` | Merges |
| `setup-failed` | Refused, the text names retry and rework | Refused, there is no commit to merge |
| `builder-tampered` | Refused, the text names rework | Refused, the latest work was never committed |
| Any other kind or stage | As today | Refused, there is nothing to override |

The last two kinds park before the driver records the round's head (`setup.rs:43`,
`permissions.rs:103`). Today an approve there fails in the merge, or merges the round before.

**What `--override` accepts.** It accepts the failed checks and a review that has not run or did not
finish. It does not accept open blockers:

| State of the job, parked as `checks-failed` | Needed |
|---|---|
| No open blockers | `--override` |
| The last review has open blockers | `--override` and `--waive` |

The second row is common: a review asks for changes, the fix breaks the checks, and the rounds run
out. Each fix round resets the reviews to pending, so `approve_refusal` sees open changes and a
missing review, and refuses every flag (`board.rs:414`). With both flags it must now allow the merge.
Without `--override` that refusal stays.

- The reason follows the rules of the waive reason: one line, not empty, same length limit.
- The rule lives in `approve_refusal`, so the CLI, the API, the queue and `factory retry` share it.
- The API takes an optional `override_reason`, and the queued request stores it. Old requests still
  parse. It may come with `waive_reason`. It is refused with `without_review`, which it covers.
- The merge keeps its own checks: the tip is the recorded head, `main` is clean, no scope violation.

**When `main` moved.** The merge first syncs the job and runs the checks on the new head, as today.
An override covers only the head it was given for. When the checks fail again, the job parks as
`checks-failed` and needs a new override. Nothing is stored for a later head.

**Sync parks.** "checks failed after sync" and "final checks failed after sync" park as `other` today.
They become `checks-failed`, on the requested path (`sync.rs`) and the automatic one (`merge.rs:475`,
which drops the kind). Both record the failure under the `checks` gate.

**Record.** The approve gate line is `waived`, with the detail
`approved by the user, checks failed: <reason>`. With a waiver it reads
`approved by the user, checks failed, waived N blockers: <reason>`. The ledger line has the same text.
When the two reasons differ, the waiver keeps its own in `waivers.json` and the line shows the
override's. When the merged head has no counted review, the driver also writes `review: skipped` with
the detail `last fix not reviewed`, or `not reviewed` when no review ever counted.

Every `approve` gate line gets an optional `by` field: `auto` for an auto-merge, `user` for a human
approval. A `retried` line has none. Readers ignore it when it is missing.

### 5. The job card

The card keeps its layout. Three things change in `dashboard/static/`:

1. **Button.** On a `checks-failed` card, Approve reads `Approve anyway`. The copyable command is
   `factory approve <id> --override "<reason>"`, plus `--waive "<reason>"` when blockers are open. A
   `setup-failed` or `builder-tampered` card shows no approve button and no approve command.
2. **Dialog.** It reuses the waive dialog, with the title `Approve job 130 with failed checks` and the
   field `Why merge with failed checks?`. A warning above the field names the stop reason from the
   card. It adds `The last fix was not reviewed.` when the head has no counted review, and
   `N review blockers are still open.` when blockers are open. One reason fills both the override and
   the waiver. An empty reason shows `Enter a reason to approve this job.` and sends nothing. The
   submit button reads `Approve anyway`.
3. **Summary.** A merged card counts failed gates: `13 passed · 1 failed · 1 note`. Today the failed
   gate is left out.

The approved mock is `.superpowers/brainstorm/4001026-1797140186/content/job-card-v3.html`, a local
file that is not in git.

## Delivery

| Step | What | How |
|---|---|---|
| 1 | Review range (section 1) | One factory job, merged and installed before the next starts |
| 2 | Override file (sections 2 and 3) and its test | A direct commit, since a job for it would park on `no-checks` |
| 3 | Approve and card (sections 4 and 5) | A series of two factory jobs, after step 2 |
| 4 | Issues for the non-goals | `gh` issues |

The driver that runs step 1 still has the gap. Its ledger is read before the job counts as done: when
round 1 fails its checks, the whole diff is reviewed by hand.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| `reviewed_head` no longer exists in the repo | Counts as not an ancestor, so the whole job is reviewed |
| The ancestor check fails with another git error | The stage stops with that error, as other git errors do |
| A retry reviews a head that already has a verdict | The whole job is reviewed, so the diff is never empty |
| A broken `.factory/override.toml` | The config fails closed, as today |
| An older `factory` reads a board or request with the new fields | It ignores them, or the plan bumps what it must |

## Testing

`factory-engine`:

- Failed checks in round 1, pass in round 2: the review diff holds both rounds.
- Review asks for changes, round 2 fails checks, round 3 passes: the diff starts at round 1's head.
- A round with a missing verdict: the next review still covers it.
- A sync of an approved head whose checks fail, then a rework: the review covers the merge and the fix. A
  retry that syncs reviews the whole job, as today.
- Review, changes, fix, review: the second review sees only the fix.
- A rebased branch and a re-reviewed head: both review the whole job.
- A sync that stops on failed checks parks as `checks-failed` under the `checks` gate, on both paths.
- An override, then a moved `main`, then failing checks: the job parks again and needs a new reason.

`factory-core`: the override file tests, with a made-up new file that must be reported, each row of both approve tables with each flag combination, and a board without the new
field. One case builds the board through a real fix round, so the reviews are reset as in a live job.

`factory-cli`, `factory-supervisor`: `--override` and `override_reason`, the refusal texts, the gate
and ledger lines, and an old queued request.

`dashboard`: the button, command and dialog, no approve on the other two stops, an empty reason, the open-blockers case,
the summary count, and an escaped reason.

## Docs

Update "Merge rules", "Gate record" and "Retry" in `docs/reference/software-factory.md`, the approve
command in `factory-admin-manual.md` and `factory-user-guide.md`, the approve body in
`factoryd-api.md`, and the dashboard README if it names the approve dialog.

## Constraints

- New board, gate and request fields are optional.
- Only the driver writes the board, the ledger and the gate record.
- A missing or broken config still makes every diff risky.

## Acceptance criteria

Review range, step 1:

- A round that no reviewer judged is part of the next review, also after failed checks or a failed sync.
- A fix round after a counted review reviews only the new work.
- The `review` gate detail, the ledger and the prompt say what the review covered.

Override file, step 2:

- A change to a listed file makes the diff risky, and a listed path that does not exist fails a test.
- A file of any crate, tests aside, that is neither risky nor on the "not risky" list fails a test.
- A changed crate also tests its direct dependents.

Approve rule, step 3, first job:

- A plain approve of a `checks-failed` job is refused, and `--override "<reason>"` merges it.
- Open blockers also need `--waive`.
- `setup-failed` and `builder-tampered` jobs cannot be approved.
- Checks that fail after a sync park the job as `checks-failed`, and an earlier override does not count.
- The gate record and the ledger name the reason, and the gate record says who approved.

Card, step 3, second job:

- A `checks-failed` card offers `Approve anyway`, and the dialog sends nothing without a reason.
- A `setup-failed` or `builder-tampered` card offers no approve.
- A merged card counts failed gates.

## Decisions

- Fix problems 1 to 4 first, and file the rest as issues. Decided by: user
- Remember the last reviewed commit. Decided by: user
- Keep the risk list and the dependents rule in `.factory/override.toml`. Decided by: user
- Approving over failed checks needs a reason. Decided by: user
- Failed setup and builder tampering cannot be approved, since there is nothing valid to merge. Decided by: user
- The card design in section 5, shown as a mock. Decided by: user
- Leave Rocket out and file an issue. Decided by: user
- The large risk list, with the settings code and the agent prompts. Decided by: user
- `build.rs` and `board.rs` on that list. Decided by: user
- `--override` also accepts a review that has not run. Decided by: user
- `--override` with `--waive` can merge over open blockers. Decided by: user
- An override covers one head only, and a sync that fails checks asks again. Decided by: user
- A merge of an unreviewed head writes `review: skipped`. Decided by: user
- New source files must be classified, or a test fails. Options: a classifying test, both folders risky, the fixed list only. Chosen: the test. Decided by: user
- The safety rules cover every crate, with ten more gate files on the list. Options: all crates, checks and merge only, engine and core only. Chosen: all crates. Decided by: user
- The asset files are risky, and the new-file test covers every file type. Options: cover them, accept the gap. Chosen: cover them. Decided by: user
- The 15 files found while sorting are risky too. Options: all 15, the 10 most direct, none. Chosen: all 15. Decided by: user

## Left to the builder

Names of helpers, where the review-start rule lives, exact refusal wording, and how the tests build
their rounds.
