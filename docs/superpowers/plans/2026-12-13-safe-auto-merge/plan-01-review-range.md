# Safe auto-merge 1: review every line

> **Spec:** docs/superpowers/specs/2026-12-13-safe-auto-merge-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A review starts at the last commit a reviewer judged, so no round can merge unreviewed.

**Commit:** fix(engine): review every unreviewed round

**Architecture:** The board job remembers the head of the last review in which every role that ran gave a verdict. The review stage picks its diff start from that field and falls back to the merge base. The gate record, the ledger and the prompt say what the review covered. Only section 1 of the spec is in scope.

**Tech Stack:** Rust, git2, serde.

## Global Constraints

- Run cargo from the repo root with `-j4` and `-p <crate>`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")`.
- Code comments are short full sentences that end with a period. No emojis.
- Before finishing a task run `cargo fmt -p <crate>` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings` for each crate touched.
- The new board field is optional and left out when empty. Only the driver writes the board.
- Git goes through `factory_git::Repo`, never the git CLI. No `Cargo.toml` changes.
- `prev_head` stays on the board and is still written. The review stops reading it.
- A fix round after a counted review still reviews only the new work.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-core/src/board.rs` | the `reviewed_head` field |
| `crates/factory-engine/src/ports.rs`, `probe.rs` | the field in `JobView` and the probe job |
| `crates/factory-engine/src/review.rs` | the start rule, setting the field, the gate and ledger text |
| `crates/factory-engine/src/sync.rs`, `series_guard.rs` | clearing the field |
| `crates/factory-engine/src/specs.rs` | the prompt for a range wider than one round |
| `docs/reference/software-factory.md` | the review range rule |

## Review Focus

1. Checks fail twice in a row after a review. The next review must hold both fixes. Pinned by `two_failed_rounds_after_a_review_are_both_reviewed`.
2. One of two reviewers gives no verdict. The round must count as unreviewed for both. Pinned by `one_missing_role_keeps_the_old_start`.
3. A job was in flight when the factory was upgraded. Its next review must hold the whole job. Pinned by `a_job_without_the_field_is_reviewed_whole`.
4. The stored commit is gone from the repo. The review must hold the whole job, not stop. Pinned by `an_unknown_reviewed_head_reviews_the_whole_job`.
5. The same head is reviewed again after a retry. The diff must not be empty. Pinned by `a_second_review_of_one_head_is_whole`.

---

### Task 1: The review starts at the last judged commit

**Files:**
- Modify: `crates/factory-core/src/board.rs` (`Job`, `Job::new`), `crates/factory-core/tests/job_tokens.rs`
- Modify: `crates/factory-engine/src/ports.rs` (`JobView`), `crates/factory-engine/src/probe.rs`
- Modify: `crates/factory-engine/src/review.rs`, `crates/factory-engine/src/sync.rs`, `crates/factory-engine/src/series_guard.rs`
- Test: `crates/factory-engine/tests/review_decide.rs`, `multi_review.rs`, `sync_review.rs`

**Interfaces:**
- Consumes: `Repo::is_ancestor(older, newer)`, `GitError::NotFound`, `Engine::range_start(base, head)`, `ReviewRun`.
- Produces: `Job.reviewed_head: Option<String>` and the same field on `JobView`; in `review.rs` `fn review_start(&self, job: &JobView, whole_base: &str, head: &str) -> Result<String, EngineError>`. The logic reads git through the concrete `factory_git::Repo`, as the rest of the review stage does, and agents stay behind the `AgentRunner` port.

- [ ] **Step 1: Read** `review_stage_as` in `review.rs` lines 59 to 90 and 180 to 308, `sync_with` in `sync.rs`, and the helpers `build_and_pass_checks`, `second_round`, `failing_check` in `tests/review_decide.rs`.

- [ ] **Step 2: Write the failing core test** in `job_tokens.rs`:

```rust
#[test]
fn reviewed_head_is_optional_and_round_trips() {
    let mut job = Job::new("001", "d", "s", "2026-12-13", "f", 1.0);
    let text = serde_json::to_string(&job).expect("json");
    assert!(!text.contains("reviewed_head"), "{text}");
    let old: Job = serde_json::from_str(&text).expect("parse");
    assert_eq!(old.reviewed_head, None);
    job.reviewed_head = Some("abc".to_string());
    let back: Job = serde_json::from_str(&serde_json::to_string(&job).expect("json")).expect("parse");
    assert_eq!(back, job);
}
```

- [ ] **Step 3: Write the failing engine tests.** The reviewer's prompt names its diff file, `review-<from7>..<to7>.diff`. Assert on that name through a helper `fn diff_name(from: &str, to: &str) -> String`, and take prompts from `ScriptedRunner::specs_for("reviewer")`. H1, H2 and H3 are the heads of rounds 1, 2 and 3. Drive rounds through `build_stage`, `checks_stage`, `review_stage` and `apply_decision`, so the board changes as in a live job. Every builder effect writes a new file.

| Test | File | Story | The last review's diff starts at |
|---|---|---|---|
| `a_round_with_failed_checks_is_reviewed_later` | `review_decide.rs` | round 1 fails checks, round 2 passes | the merge base; the `.names` file lists the files of both rounds |
| `a_fix_after_a_review_is_reviewed_alone` | `review_decide.rs` | round 1 gets CHANGES, round 2 passes | H1 |
| `two_failed_rounds_after_a_review_are_both_reviewed` | `review_decide.rs` | round 1 gets CHANGES, rounds 2 and 3 fail checks, round 4 passes; `fix_rounds = 4` | H1 |
| `a_review_without_a_verdict_is_covered_again` | `review_decide.rs` | round 1's reply has no verdict line, round 2 passes | the merge base |
| `a_job_without_the_field_is_reviewed_whole` | `review_decide.rs` | round 2 passes with `prev_head` set and `reviewed_head` cleared by hand | the merge base |
| `an_unknown_reviewed_head_reviews_the_whole_job` | `review_decide.rs` | `reviewed_head` is 40 zeros | the merge base |
| `a_second_review_of_one_head_is_whole` | `review_decide.rs` | `review_stage` runs twice on H1 | the merge base, both times |
| `one_missing_role_keeps_the_old_start` | `multi_review.rs` | round 1: code says CHANGES, security gives no verdict; round 2 passes | the merge base, for both roles; `reviewed_head` is `None` after round 1 |
| `a_fix_after_a_failed_sync_covers_the_merge` | `sync_review.rs` | an approved head, `main` moves, the sync's checks fail, a rework starts a fix round that passes | the approved head |

The rework in `a_fix_after_a_failed_sync_covers_the_merge` does what `rework` in `factory-cli/src/commands.rs` does for `ReworkKind::NextRound`: it writes `changes-r<n>.md` and moves the job to the next round at stage `build`. Do not use `retry_job` there, because `SyncCaller::Retry` clears the field and reviews the whole job.

Also assert in `a_fix_after_a_review_is_reviewed_alone` that `reviewed_head` is H1 after round 1 and H2 after round 2.

- [ ] **Step 4: Run them to see them fail**

Run: `cargo test -j4 -p factory-core reviewed_head` and `cargo test -j4 -p factory-engine --test review_decide reviewed`
Expected: FAIL, `no field 'reviewed_head' on type 'Job'`.

- [ ] **Step 5: Add the field.** Copy the serde attributes of `prev_head`. The doc comment reads: `/// The last head that every reviewer gave a verdict on. Absent in older boards.` Fill it in `JobView` and set it to `None` in `Job::new` and `probe.rs`.

- [ ] **Step 6: Implement `review_start`.** It returns `reviewed_head` when the field is set, differs from `head` and is an ancestor of `head`. In every other case it returns `whole_base`. `GitError::NotFound` counts as not an ancestor. Any other git error goes through `git_err`. `review_stage_as` uses it in place of `job.prev_head`. The `no_change` case keeps `whole_base`.

- [ ] **Step 7: Set and clear it.** In the `update` that stores `last_review`, set `reviewed_head` to the reviewed head when no entry of `verdicts` is `Verdict::Missing`. This holds for every `ReviewRun`. Set it to `None` next to both `j.prev_head = None` lines, in `sync.rs` and in `clear_tree_fields` of `series_guard.rs`.

- [ ] **Step 8: Fix the fixtures.** `approved_job_*` in `tests/common/mod.rs` builds an approved job by hand. Give it `reviewed_head` equal to its head, because an approved job was reviewed. A sync test that clears `prev_head` to ask for a whole review clears `reviewed_head` instead. Do not loosen an assertion to make a test pass.

- [ ] **Step 9: Run the tests**

Run: `cargo test -j4 -p factory-core` and `cargo test -j4 -p factory-engine`
Expected: PASS, 0 failed.

---

### Task 2: The record and the prompt say what was covered

**Files:**
- Modify: `crates/factory-engine/src/review.rs` (`review_line`, the rulings), `crates/factory-engine/src/specs.rs` (`ReviewerExtra`, `review_spec`)
- Modify: `docs/reference/software-factory.md`
- Test: `crates/factory-engine/tests/gate_record.rs`, `review_decide.rs`, the tests module of `review.rs`

**Interfaces:**
- Consumes: `Job.reviewed_head`, `review_start`.
- Produces: `fn review_line(parts: &[RolePart], skipped: &[&str], blockers: u32, covered: Option<usize>, file: &str) -> (GateResult, String)`, where `covered` is the changed lines of the whole job and is `None` when a role gave no verdict; `ReviewerExtra.wider: bool`, true when the diff holds more than the last round. The reviewer still runs behind the `AgentRunner` port.

- [ ] **Step 1: Write the failing tests.**

| Test | Assertions |
|---|---|
| `review_line_names_the_coverage` (in `review.rs`) | two approving roles and `Some(1245)` give `code APPROVE, security APPROVE, all 1245 lines reviewed, review-code-r2.md`; `None` gives the text without the `lines reviewed` part |
| `the_review_gate_counts_the_whole_job` (`gate_record.rs`) | round 1 fails checks, round 2 is approved: the `review` pass line and the `diff-cap` line of round 2 hold the same number |
| `the_ledger_names_the_review_range` (`review_decide.rs`) | the ledger holds `review range round 2: <from7>..<to7>` on its own line, and the line `review round 2 (checks) verdict Approve, 0 blockers` is unchanged |
| `a_wider_review_asks_for_every_change` (`review_decide.rs`) | CHANGES, failed checks, pass: the last prompt starts `Review the changes since the last review for the job.`, holds `The diff holds every change since the last review, not only the last fix. Inspect all of it.` and does not hold `Inspect the fix diff only.` |
| `a_plain_fix_review_keeps_its_prompt` (`review_decide.rs`) | CHANGES, pass: the prompt starts `Review this round's diff for the job.` and holds `Inspect the fix diff only.` |

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -j4 -p factory-engine review_line_names` and `cargo test -j4 -p factory-engine --test review_decide wider`
Expected: FAIL, a wrong argument count and a missing prompt line.

- [ ] **Step 3: Implement.** The range goes in its own ruling, because `round_line` in `park.rs` parses the end of the review line. `wider` is true for a round review after round 1 whose start differs from `prev_head` and that is not a no-change round. Both prompt forms in `review_spec` use it for the first sentence, and `scope` uses it for the third.

- [ ] **Step 4: Update the docs.** In `software-factory.md`, under "Merge rules", state the start rule in three sentences: the last commit every reviewer judged, the whole job when there is none, and the sync case. Under "Gate record", add the coverage to the `review` detail.

- [ ] **Step 5: Run the tests**

Run: `cargo test -j4 -p factory-engine` and `cargo test -j4 -p factory-cli`
Expected: PASS, 0 failed.

Next plan: none
