# Intake reliability 2: one pass, no stuck claim, no silent skip

> **Spec:** docs/superpowers/specs/2026-12-13-intake-reliability-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** One intake pass runs at a time per project, a crash never leaves an item as running, and every skipped item is named with its remedy.

**Commit:** fix(intake): hold the lease and settle old claims

**Architecture:** `run_intake` takes the project lease before any source call. Under that lease every claim file on disk is an orphan, so a pass first settles those through the `WorkSource` port. `WorkSource::pick` also returns what it skipped. The files live in `intake_state.rs`, which the first plan made.

**Tech Stack:** Rust.

## Global Constraints

- Run cargo from the repo root with `-j4` and `-p <crate>`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")` and `expect_err`.
- Code comments are short full sentences that end with a period. No emojis.
- Before finishing a task run `cargo fmt -p <crate>` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings` for each crate touched.
- No agent text, no issue text and no local path goes to GitHub or Notion.
- A dry run takes no lease, writes no file and posts nothing. `intake = false` still returns `Off` before anything else.
- The last output line stays `no issue` or `no card`, because `factoryd` matches it.
- No new setting, no board field and no new file in `crates/`.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-engine/src/intake.rs` | the lease, the settling of old claims, the skip reasons of GitHub |
| `crates/factory-engine/src/intake_state.rs` | `claim.json`, `skipped.json` and `edit-told.json` |
| `crates/factory-engine/src/work_source.rs` | the port: `pick`, `is_claimed`, `tell_skipped`, and `WorkKey::from_dir_name` |
| `crates/factory-engine/src/notion/source.rs` | the same for cards |
| `crates/factory-engine/src/project_lease.rs` | the busy text for an intake pass |
| `crates/factory-cli/src/intake.rs`, `status.rs`, `commands.rs` | the skip lines |
| `docs/reference/software-factory.md`, `projects-and-supervisor.md`, `docs/guides/notion-intake.md` | the rules |

## Review Focus

1. A person has already relabelled the issue after the crash. It must be left alone. Pinned by `a_claim_a_person_moved_is_dropped`.
2. GitHub is down while an old claim is settled. The claim must not be forgotten. Pinned by `a_claim_the_source_cannot_read_is_kept`.
3. The daemon polls every 15 minutes and the edited issue stays. It must not get a comment per poll. Pinned by `an_edited_issue_is_told_once_per_label`.
4. A stranger adds the intake label. The factory must not post for them. Pinned by `an_untrusted_label_posts_nothing`.
5. A claim file is broken or names a folder outside. Nothing may be relabelled. Pinned by `a_broken_claim_file_is_left_alone`.

---

### Task 1: One pass at a time

**Files:**
- Modify: `crates/factory-engine/src/intake.rs` (`run_intake`), `crates/factory-engine/src/project_lease.rs` (`ProjectLeaseError::Held`)
- Modify: `docs/reference/software-factory.md` (Issue intake), `docs/reference/projects-and-supervisor.md` (the project lease)
- Test: `crates/factory-engine/tests/intake.rs`, `crates/factory-engine/tests/project_lease.rs`, `crates/factory-cli/tests/intake_cmd.rs`

**Interfaces:**
- Consumes: `Driver::hold_project(&self, job: &str) -> Result<ProjectGuard<'_>, EngineError>`, where a held lease is `EngineError::ProjectBusy`. `main.rs` already turns that into exit code 75. The lease is a concrete engine type, so there is no port for it.
- Produces, in `intake.rs`: `pub const INTAKE_LEASE: &str = "intake"`, the job name in the lease file, exported from `lib.rs`.

- [ ] **Step 1: Read** `hold_project`, `take_project` and `ProjectGuard` in `compat.rs`, `run_series` in `runloop.rs`, `project_lease.rs`, and `SeriesFixture::owned` and `other_driver` in `tests/common/mod.rs`. A nested hold of the same owner renews the lease.

- [ ] **Step 2: Write the failing tests.** In `tests/intake.rs` add a setup variant whose driver has the lease owner `pass-a` (`with_lease_owner`), and:

```rust
#[test]
fn a_pass_on_a_busy_project_changes_nothing() {
    let it = setup_owned(one_plan);
    hold_by_other(&it);
    let err = github_pass(&it.driver, &it.tracker, false).expect_err("busy");
    assert!(matches!(err, EngineError::ProjectBusy(_)), "{err}");
    assert!(it.tracker.calls().is_empty(), "{:?}", it.tracker.calls());
    assert!(!it.driver.layout().intake_dir().exists());
    assert!(it.driver.store().load().expect("board").drafts.is_empty());
}
```

`hold_by_other` calls `acquire_project_lease` on the state folder with the owner `someone-else`, the job `001` and 600 seconds.

| Test | Setup | Assertion |
|---|---|---|
| `two_passes_claim_one_issue_once` | the drafter closure calls `acquire_project_lease` for `someone-else` on the state folder, which is `draft.ancestors().nth(3)`, and stores the result | the stored result is `Held` with the job `intake`; `factory: running` was added once; the lease file is gone after the pass |
| `a_dry_run_works_in_a_busy_project` | `hold_by_other` | the dry run gives `DryRun` for `#7` |
| `a_failed_pass_releases_the_lease` | `refused.md` | the lease file is gone after the pass |

In `project_lease.rs`, `a_busy_intake_pass_names_no_cancel_command`: the `Held` text for the job `intake` starts with `project is busy: an intake pass is running (leased by a`, does not contain `factory cancel` and contains `project.lease`. The text for job `001` does not change. In `intake_cmd.rs`, `intake_in_a_busy_project_is_the_busy_error`: with the lease of another owner `fx.run(&["intake"])` gives `CliError::Engine(EngineError::ProjectBusy(_))` and no label edit.

- [ ] **Step 3: Run** `cargo test -j4 -p factory-engine --test intake` and `cargo test -j4 -p factory-engine --test project_lease a_busy_intake`. Expected: `a_pass_on_a_busy_project_changes_nothing` fails because the issue is claimed, and the text test fails on `job intake is running`.

- [ ] **Step 4: Implement.** In `run_intake` the order is: `Off`, the codex refusal, the drafter file check, then the lease unless it is a dry run, then the pick. The guard lives to the end of the function.

- [ ] **Step 5: Run** `cargo test -j4 -p factory-engine` and `cargo test -j4 -p factory-cli --test intake_cmd`. Expected: all pass, with 5 new engine tests and 1 new CLI test.

- [ ] **Step 6: Update the docs.** Intake holds the project lease as `intake` for the whole pass, so a manual `run`, `approve` or `retry` is refused as busy until it ends, and a pass that finds the project busy changes nothing and exits with 75.

### Task 2: Claims that survive a crash

**Files:**
- Modify: `crates/factory-engine/src/intake_state.rs`, `intake.rs`, `work_source.rs`, `notion/source.rs`
- Modify: `crates/factory-engine/tests/intake.rs` (`FakeSource`)
- Modify: `docs/reference/software-factory.md`, `docs/guides/notion-intake.md` (sections 10 and 11)
- Test: the tests modules of `intake_state.rs` and `work_source.rs`, `crates/factory-engine/tests/intake.rs`, `crates/factory-engine/tests/notion_source.rs`

**Interfaces:**
- Consumes: `Layout::intake_item_dir`, `settle_failure`, the code `interrupted` of `sentence_of`, and the lease of the first task.
- Produces, on the port `WorkSource`:

```rust
/// True when the item is still marked as taken by a pass. An error when the source cannot say, or
/// when the key belongs to another kind of source.
fn is_claimed(&self, key: &WorkKey) -> Result<bool, EngineError>;
```

- Produces, in `work_source.rs`: `pub fn from_dir_name(name: &str) -> Option<WorkKey>`, the inverse of `dir_name`. It returns `None` unless the key gives back exactly `name`, and `None` for issue 0.
- Produces, in `intake_state.rs`:

```rust
pub(crate) struct Claim { pub key: WorkKey, pub jobs: Vec<String> }
pub(crate) fn write_claim(layout: &Layout, key: &WorkKey, jobs: &[String]) -> std::io::Result<()>;
pub(crate) fn drop_claim(layout: &Layout, key: &WorkKey) -> std::io::Result<()>;
/// Every readable claim, sorted by folder name. One that cannot be read is logged and left alone.
pub(crate) fn read_claims(layout: &Layout) -> Vec<Claim>;
```

The file is `<item dir>/claim.json` with `{"item": "7", "jobs": ["001"]}`, written with `factory_core::write_atomic`. `item` must equal the name of its folder, else the file counts as broken.

- [ ] **Step 1: Read** section 2 of the spec, `run_intake`, `settle_failure` and `first_unmerged` in `intake.rs`, `NotionSource::read_card` and `set_status`, `Page` in `notion/types.rs`, and `a_failure_after_the_claim_leaves_the_card_building` in `notion_source.rs`.

- [ ] **Step 2: Write the failing unit tests.** `work_source.rs`, `a_dir_name_reads_back`: `7` and `card-` with 32 hex characters read back to their key, and `0`, `07`, `+7`, `..`, `card-x`, `usage.jsonl` and an empty text give `None`. `intake_state.rs`, `a_claim_round_trips_and_drops`: write with no jobs, write again with `001` and `002`, `read_claims` gives one claim with both, after `drop_claim` it gives none, and a second `drop_claim` is `Ok`. `a_broken_claim_is_not_read`: a file with `{`, and one in folder `8` whose item is `7`, give no claim and both files stay.

- [ ] **Step 3: Write the failing integration tests** in `tests/intake.rs`. `orphan(&it, 7, &["001"])` writes the claim file as plain JSON, and the fixture gets the labels with `FakeTracker::with_labels(7, &["factory: running"])` and no listed issue.

```rust
#[test]
fn an_orphaned_claim_is_settled_once() {
    let it = setup_running(Vec::new());
    orphan(&it, 7, &[]);
    assert_eq!(pass(&it), IntakeOutcome::NoIssue);
    assert_eq!(pass(&it), IntakeOutcome::NoIssue);
    assert_eq!(edits(&it), vec![(7, s(STATE_NEEDS_HUMAN), s(STATE_RUNNING))]);
    let said = comments(&it);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].1.contains("reason: interrupted\nThe pass was cut off before it finished."),
        "{}",
        said[0].1
    );
    assert!(!said[0].1.contains("job:"), "{}", said[0].1);
}
```

| Test | Setup | Assertion |
|---|---|---|
| `an_orphaned_claim_names_its_job` | jobs `001` merged and `002` at build on the board, claim with both | the comment has `job: 002`, and both board entries are unchanged |
| `a_claim_a_person_moved_is_dropped` | the issue has the label `factory` instead, and in a second setup it is closed | no edit, no comment, the claim file is gone |
| `a_claim_the_source_cannot_read_is_kept` | `fail_on("labels_of")`, and issue `#8` is ready | the claim file of 7 stays, and the pass takes `#8` |
| `a_broken_claim_file_is_left_alone` | `claim.json` holds `{` | no edit, the file stays, the pass goes on |
| `a_dry_run_settles_no_claim` | an orphan and a dry run | no edit, the claim file stays |
| `the_claim_file_lives_as_long_as_the_claim` | the drafter closure reads `draft.parent()/claim.json` | it held item `7` and no jobs; it is gone after a merge, and after a refusal |
| `a_source_error_after_the_claim_keeps_the_file` | `fail_on("comment")` with `one_plan` | the pass is an error, and the file names job `001` |

In `notion_source.rs`, `is_claimed_reads_the_status`: `Building` gives true, `Ready` false, `Building` in the trash false, a 500 reply an error, and an issue key an error without a call.

- [ ] **Step 4: Run** `cargo test -j4 -p factory-engine claim`. Expected: it does not compile, `cannot find function write_claim`.

- [ ] **Step 5: Implement** the files, `from_dir_name` and `is_claimed`. On GitHub it is true when `is_closed` is false and `labels_of` has `STATE_RUNNING`, compared without regard to case.

- [ ] **Step 6: Implement the pass.** After the lease and before the pick, each claim is checked and settled as the spec says, through `settle_failure` with a `WorkItem` that has the key and empty texts. The claim is written just before `source.claim`, and a failed write ends the pass with an error. It is written again with the job ids before `picked_up`, and dropped after `merged` or `settle_failure` returned `Ok`. A failed drop is logged.

- [ ] **Step 7: Run** `cargo test -j4 -p factory-engine`. Expected: all pass, with 3 new unit tests and 9 new integration tests.

- [ ] **Step 8: Update the docs.** An item left as running by a crash is settled by the next pass on the same machine with `interrupted`. The job stays on the board and `factory run <id>` continues it. In `notion-intake.md` the limit `the card stays at Building until you move it` becomes: until the next pass on this machine settles it.

### Task 3: Skips a person can see

**Files:**
- Modify: `crates/factory-engine/src/intake.rs` (`pick_next`, `eligible`, `pick_issue`, `IntakeReport`), `work_source.rs`, `notion/source.rs`, `intake_state.rs`, `lib.rs`
- Modify: `crates/factory-cli/src/intake.rs` (`render_report`), `status.rs`, `commands.rs` (the `Status` arm)
- Modify: `docs/reference/software-factory.md`, `docs/guides/notion-intake.md`
- Test: the tests modules of `intake.rs` and `work_source.rs`, `crates/factory-engine/tests/intake.rs`, `notion_source.rs`, `crates/factory-cli/tests/intake_cmd.rs`

**Interfaces:**
- Consumes: `Layout::intake_item_dir`, `render_report`.
- Produces, in `work_source.rs`, exported from `lib.rs`:

```rust
#[derive(Debug, Clone, PartialEq)]
pub enum SkipReason {
    /// The body or title changed at or after the label event at this time.
    Edited { label_at: String },
    Untrusted,
    Unread,
    CardEditor,
    CardChanged,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Skip { pub key: WorkKey, pub why: SkipReason }
impl Skip { /** The one fixed line with the remedy. */ pub fn line(&self) -> String; }
#[derive(Debug, PartialEq)]
pub struct Picked { pub item: Option<WorkItem>, pub skipped: Vec<Skip> }
```

- Changes the port: `fn pick(&self) -> Result<Picked, EngineError>`, and adds `fn tell_skipped(&self, skip: &Skip) -> Result<(), EngineError>`, which posts the fixed comment. The Notion source returns `Ok(())` without a call.
- `pick_next` keeps its parameters and returns `(Option<IssueInfo>, Vec<Skip>)`. `IntakeReport` gets `pub skipped: Vec<Skip>`.
- Produces, in `intake_state.rs`: `pub(crate) fn write_skipped(layout: &Layout, lines: &[String]) -> std::io::Result<()>` and `pub fn read_skipped(layout: &Layout) -> Vec<String>` (empty when the file is missing or broken) for `<intake dir>/skipped.json`, a JSON list of lines. Also `told_at`, `set_told` and `clear_told` for `<item dir>/edit-told.json`, `{"label_at": "<time>"}`.

- [ ] **Step 1: Read** section 5 of the spec, `eligible` and its unit tests in `intake.rs`, `NotionSource::pick`, and the `Status` arm in `commands.rs`.

- [ ] **Step 2: Write the failing unit tests.** `work_source.rs`, `every_skip_has_its_line`: the five lines of the spec table, exact, for `#75` and for a card. In `intake.rs` change the helpers `pick` and `pick_edited` to return the issue number of the first part, and add `pick_next_names_what_it_skipped`: issue 3 edited, issue 4 labelled by `mallory`, issue 5 with a failed lookup and issue 6 good, in that age order, give item 6 and the skips `(3, Edited)`, `(4, Untrusted)`, `(5, Unread)`. A fifth issue after 6 is not looked at.

- [ ] **Step 3: Write the failing integration tests.** `with_edited_at(7, <a time after the label event>)` makes the issue edited.

```rust
#[test]
fn an_edited_issue_is_told_once_per_label() {
    let it = setup_edited("2026-12-01T00:00:00Z");
    assert_eq!(pass(&it), IntakeOutcome::NoIssue);
    assert_eq!(pass(&it), IntakeOutcome::NoIssue);
    assert_eq!(
        comments(&it),
        vec![(
            7,
            "factory: skipped\nThis issue was edited after the intake label was set. \
             A trusted user must remove the label and add it again."
                .to_string()
        )]
    );
    assert!(edits(&it).is_empty());
    // A new label event that is followed by another edit is told again.
    relabel_and_edit(&it, "2026-12-02T00:00:00Z", "2026-12-03T00:00:00Z");
    pass(&it);
    assert_eq!(comments(&it).len(), 2);
}
```

| Test | Setup | Assertion |
|---|---|---|
| `an_untrusted_label_posts_nothing` | the label actor is `mallory` | no comment, and the report has the skip `Untrusted` |
| `a_failed_skip_comment_is_tried_again` | `fail_on("comment")` for the first pass, then `clear_failures` | the first pass is still `NoIssue`, and the second posts one comment |
| `an_unwritable_told_file_posts_nothing` | a plain file stands where the folder `7` belongs | no comment, and the pass is `NoIssue` |
| `a_dry_run_writes_and_posts_nothing` | an edited issue, a dry run | the report has the skip, no comment, no `skipped.json`, no folder `7` |
| `skipped_json_is_replaced_by_the_next_pass` | an edited issue, then the issue list is emptied | one line, then an empty list |

In `notion_source.rs`, `an_untrusted_last_editor_is_skipped` and `a_changed_card_does_not_block_the_next_one` also assert the skip. In `intake_cmd.rs`, `a_skipped_issue_is_named_before_the_result`: the output is exactly `skipped #7: edited after the label was set. Remove the label and add it again.\nno issue`, and `factory status` then has `intake skipped:\n  #7: edited after`. `status_hides_old_skips_when_intake_is_off` writes `intake = false` after that pass and finds no block.

- [ ] **Step 4: Run** `cargo test -j4 -p factory-engine skip` and `cargo test -j4 -p factory-cli --test intake_cmd`. Expected: neither compiles, `cannot find type SkipReason`.

- [ ] **Step 5: Implement the engine.** A missing label event is `Untrusted`, and a failed lookup or a time of another form is `Unread`. The log line of each skip stays. After the pick a real pass writes `skipped.json`, then for each `Edited` skip whose time is not the told one it writes the told file, calls `tell_skipped`, and clears the file when that fails. Every failure here is logged and never ends the pass.

- [ ] **Step 6: Implement the CLI.** `render_report` prints each `Skip::line` first. The status block prints each line without its leading `skipped `, indented by two spaces, only when `cfg.intake` is on.

- [ ] **Step 7: Run** `cargo test -j4 -p factory-engine` and `cargo test -j4 -p factory-cli`. Expected: all pass, with 2 new unit tests, 6 new engine integration tests and 2 new CLI tests.

- [ ] **Step 8: Update the docs** with the skip lines, the one comment and when it is posted again.

Next plan: docs/superpowers/plans/2026-12-13-intake-reliability/plan-03-intake-reliability.md
