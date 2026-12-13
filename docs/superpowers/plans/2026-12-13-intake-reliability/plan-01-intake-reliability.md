# Intake reliability 1: a failed pass says why

> **Spec:** docs/superpowers/specs/2026-12-13-intake-reliability-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** Every failed intake pass posts a reason code with one fixed sentence, and keeps its full reason in a file, on the draft card, in `factory status` and in the command output.

**Commit:** feat(intake): say why a pass gave up

**Architecture:** A new module `intake_refusal.rs` holds the codes, their sentences and the parser of `refused.md`. A second new module `intake_state.rs` writes the reason files. `run_intake` returns an `IntakeReport` that carries the detail to the CLI. The work source port `WorkSource` still does all talking to GitHub and Notion.

**Tech Stack:** Rust, plain JavaScript in `dashboard/static`.

## Global Constraints

- Run cargo from the repo root with `-j4` and `-p <crate>`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")` and `expect_err`.
- Code comments are short full sentences that end with a period. No emojis.
- Before finishing a task run `cargo fmt -p <crate>` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings` for each crate touched.
- No agent text and no local path goes to GitHub or Notion. Comments hold fixed words, codes and job ids.
- New board fields are optional: an old board loads, and an unset field is not written.
- Paths go through `Layout`. No `Cargo.toml` changes.
- The last output line of `factory intake` stays `failed <item>: <code>`, because `factoryd` reads it.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-engine/src/intake_refusal.rs` (new) | reason codes, fixed sentences, the parser of `refused.md` |
| `crates/factory-engine/src/intake_state.rs` (new) | the files a pass leaves in the intake folder: here the reason files |
| `crates/factory-engine/src/intake.rs`, `work_source.rs`, `notion/source.rs` | use the codes, post the comments, return the report |
| `crates/factory-engine/src/spec_check.rs` | `cites_line`, the check of one `path:line` |
| `crates/factory-engine/src/drafts.rs`, `crates/factory-core/src/board.rs` | `Draft.detail` and `Draft.detail_file` |
| `crates/factory-core/src/layout.rs`, `resolve.rs` | the new paths, and both new files in `NOT_RISKY` |
| `crates/factory-cli/src/intake.rs`, `status.rs` | the output |
| `dashboard/src/model.rs`, `dashboard/static/board.js`, `dashboard.css` | the detail on the card |
| `docs/reference/software-factory.md`, `docs/guides/notion-intake.md` | the codes and where the reason is |

## Review Focus

1. The drafter's text holds a line like `merged #7 as job 001`. The result line must still be ours. Pinned by `agent_text_cannot_pass_as_a_result`.
2. The text holds terminal escape codes. They must not reach the terminal or the card. Pinned by `detail_drops_control_characters`.
3. Two passes fail in the same second with the same code. Both files must survive. Pinned by `a_reason_file_is_never_overwritten`.
4. `refused.md` is empty or not UTF-8. The pass still settles with `draft-refused`. Pinned by `a_refusal_without_text_still_settles`.
5. The reason file cannot be written. The issue must still get its label and comment. Pinned by `an_unwritable_reason_file_does_not_stop_the_settling`.

---

### Task 1: Reason codes and fixed sentences

**Files:**
- Create: `crates/factory-engine/src/intake_refusal.rs`
- Modify: `crates/factory-engine/src/lib.rs`, `intake.rs`, `work_source.rs`, `notion/source.rs`, `spec_check.rs`
- Modify: `crates/factory-core/src/resolve.rs` (`NOT_RISKY` gets `crates/factory-engine/src/intake_refusal.rs`)
- Test: the tests modules of `intake_refusal.rs` and `spec_check.rs`, `crates/factory-engine/tests/intake.rs`, `crates/factory-engine/tests/notion_source.rs`

**Interfaces:**
- Consumes: `check_ref` in `spec_check.rs`, `failure(code, key, cause)` and `draft_jobs` in `intake.rs`.
- Produces, in `intake_refusal.rs`:

```rust
/// What the drafter wrote in `refused.md`.
pub(crate) struct Refusal {
    pub code: &'static str,
    /// The file without its `Reason:` line, trimmed.
    pub text: String,
}
/// Reads the code from the first non-empty line. `tree` is the export the `Found:` lines point into.
pub(crate) fn parse_refusal(text: &str, tree: &Path) -> Refusal;
/// The one fixed sentence of a reason code. None for a code that is not known.
pub fn sentence_of(code: &str) -> Option<&'static str>;
```

- Produces, in `spec_check.rs`: `pub(crate) fn cites_line(reference: &str, tree: &Path) -> bool`, true when the reference has a line or range and `check_ref` accepts it against the canonical tree.
- Changes the port: `WorkSource::failed(&self, item: &WorkItem, code: &str, job: Option<&str>) -> Result<(), EngineError>`. The `draft: &Path` parameter goes away.
- `lib.rs` exports `sentence_of`.

- [ ] **Step 1: Read** `draft_jobs`, `failure`, `settle_failure` and `GithubSource::failed` in `intake.rs`, `NotionSource::failed`, `check_decision` and `check_ref` in `spec_check.rs`, section 3 and 4 of the spec, and in `tests/intake.rs` the tests `the_github_calls_of_a_merge_and_a_failure_do_not_change` and `a_refused_draft_labels_the_issue_needs_human`.

- [ ] **Step 2: Write the failing unit tests** in `intake_refusal.rs`. `tree()` makes a temp folder with `src/a.rs` of 3 lines.

```rust
#[test]
fn a_known_code_is_read_and_its_line_is_cut() {
    let dir = tree();
    let got = parse_refusal("\nReason: too-big\n\nFour features in one.\n", dir.path());
    assert_eq!(got.code, "too-big");
    assert_eq!(got.text, "Four features in one.");
}

#[test]
fn already_built_needs_one_real_line() {
    let dir = tree();
    for (found, code) in [
        ("Found: src/a.rs:2", "already-built"),
        ("Found: src/none.rs:1, src/a.rs:1-3", "already-built"),
        ("Found: src/a.rs", "draft-refused"),
        ("Found: src/a.rs:9", "draft-refused"),
        ("Found: ../a.rs:1", "draft-refused"),
        ("It is there already.", "draft-refused"),
    ] {
        let text = format!("Reason: already-built\n{found}\n");
        assert_eq!(parse_refusal(&text, dir.path()).code, code, "{found}");
    }
}
```

| Test | Input | Assertion |
|---|---|---|
| `the_other_codes_are_read` | `Reason: unclear`, `Reason: needs-decision` | that code |
| `a_missing_or_unknown_code_is_draft_refused` | `too big`, `Reason: build-failed`, `Reason: Too-Big`, `Reason:`, an empty text | `draft-refused`, and `text` still holds the whole input, trimmed, when the first line is no known code |
| `every_code_has_one_sentence` | the 13 codes of the spec table | the exact sentence of the table; `sentence_of("x")` is `None` |

- [ ] **Step 3: Write the failing integration tests.** In `tests/intake.rs`:

```rust
#[test]
fn a_refusal_code_reaches_the_comment() {
    let it = setup(|draft| {
        std::fs::write(draft.join("refused.md"), "Reason: needs-decision\nSECRET-MARKER\n")
            .expect("refused");
    });
    assert_eq!(
        pass(&it),
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "needs-decision".to_string()
        }
    );
    assert_eq!(
        comments(&it),
        vec![(
            7,
            "factory: needs-human\nreason: needs-decision\n\
             The issue leaves a choice open that a person must make.\n\
             Details are on the factory machine: run factory status."
                .to_string()
        )]
    );
}
```

Extend `a_failure_comment_never_contains_agent_text` to assert that no comment contains the path of `layout().intake_dir()`. Change `a_refused_draft_labels_the_issue_needs_human`: the comment does not contain the draft path. Add `a_refusal_without_text_still_settles`: `refused.md` holds `b"\xff\xfe"` in one setup and nothing in another, and both end with `draft-refused`. Update the last line of `GOLDEN` in `the_github_calls_of_a_merge_and_a_failure_do_not_change` to the new text. In `notion_source.rs`, drop the `draft` argument and expect `reason: build-failed\nThe job stopped before the merge.\nDetails are on the factory machine: run factory status.\njob: 002` and `reason: draft-refused\nThe drafter would not build this unattended.\nDetails are on the factory machine: run factory status.`

- [ ] **Step 4: Run** `cargo test -j4 -p factory-engine intake`. Expected: it does not compile, `cannot find function parse_refusal in this scope`.

- [ ] **Step 5: Implement** the module and `cites_line`. A code may stand in backticks. On a `Found:` line split the references on `, `; one good reference is enough.

- [ ] **Step 6: Implement the wiring.** `draft_jobs` reads `refused.md` as bytes with `String::from_utf8_lossy` and calls `parse_refusal` with the export. `GithubSource::failed` posts the label name, `reason: <code>`, the sentence when there is one, `Details are on the factory machine: run factory status.` and `job: <id>` when there is one, each on its own line. `NotionSource::failed` posts the same without the first line and with `issue` replaced by `card` in the sentence.

- [ ] **Step 7: Run** `cargo test -j4 -p factory-engine` and `cargo test -j4 -p factory-core every_crate_file_is_classified`. Expected: all pass, with 5 new unit tests and 2 new integration tests.

### Task 2: A reason that is kept

**Files:**
- Create: `crates/factory-engine/src/intake_state.rs`
- Modify: `crates/factory-engine/src/intake.rs`, `drafts.rs`, `lib.rs`, `crates/factory-cli/src/intake.rs` (only to read `report.outcome`)
- Modify: `crates/factory-core/src/board.rs` (`Draft`), `layout.rs`, `resolve.rs` (`NOT_RISKY` gets `crates/factory-engine/src/intake_state.rs`)
- Test: the tests module of `intake_state.rs`, `crates/factory-engine/tests/intake.rs`, `crates/factory-core/tests/board_roundtrip.rs`, `layout.rs`

**Interfaces:**
- Consumes: `parse_refusal`, `Refusal` in `intake_refusal.rs`, which this plan adds first.
- Produces, in `layout.rs`: `pub fn intake_item_dir(&self, item: &str) -> PathBuf` (`intake_dir()/<item>`) and `pub fn intake_reasons_dir(&self, item: &str) -> PathBuf` (`intake_item_dir(item)/reasons`). `item` is `WorkKey::dir_name()`.
- Produces, on `factory_core::Draft`, both optional with `#[serde(default, skip_serializing_if = "Option::is_none")]`: `pub detail: Option<String>` and `pub detail_file: Option<String>`.
- Produces, in `intake.rs`, exported from `lib.rs`:

```rust
/// Why a pass gave up, for the machine the factory runs on. It can hold agent text.
#[derive(Debug, Clone, PartialEq)]
pub struct Detail {
    pub text: String,
    /// The reason file, or None when it could not be written.
    pub file: Option<PathBuf>,
}
#[derive(Debug, PartialEq)]
pub struct IntakeReport {
    pub outcome: IntakeOutcome,
    /// Set when the pass failed.
    pub detail: Option<Detail>,
}
pub fn run_intake(driver: &Driver, source: &dyn WorkSource, dry_run: bool) -> Result<IntakeReport, EngineError>;
```

- Produces, in `intake_state.rs`:

```rust
/// Writes one reason file and returns its path. A name that exists moves the seconds up by one.
/// Keeps the newest 20 files of the folder.
pub(crate) fn write_reason(dir: &Path, secs: u64, code: &str, text: &str) -> std::io::Result<PathBuf>;
/// The text as a person may see it. It keeps `\n`, printable ASCII (`' '..='~'`) and non-ASCII characters
/// that are alphanumeric. Every other character becomes a space. Trimmed, then cut at 2000 characters.
pub(crate) fn clean_detail(text: &str) -> String;
```

- `fail_intake_draft(driver, key, code, detail: &Detail, now)` fills the two `Draft` fields.

- [ ] **Step 1: Read** `draft_jobs`, `Failure`, `settle_failure` and `run_intake` in `intake.rs`, `drafts.rs`, `Draft` in `board.rs`, and `drafts_round_trip_with_every_field` in `board_roundtrip.rs`.

- [ ] **Step 2: Write the failing unit tests** in `intake_state.rs`:

```rust
#[test]
fn a_reason_file_is_never_overwritten() {
    let dir = tempfile::tempdir().expect("dir");
    let first = write_reason(dir.path(), 100, "too-big", "one").expect("first");
    let second = write_reason(dir.path(), 100, "too-big", "two").expect("second");
    assert_eq!(first, dir.path().join("100-too-big.md"));
    assert_eq!(second, dir.path().join("101-too-big.md"));
    assert_eq!(std::fs::read_to_string(first).expect("read"), "one");
}

#[test]
fn detail_drops_control_characters() {
    assert_eq!(clean_detail("a\u{1b}[31mb\r\nc\u{202e}d\u{7}"), "a [31mb \nc d");
    // Hidden characters and other line breaks are not on the list of kept ones.
    for c in ['\u{ad}', '\u{180e}', '\u{85}', '\u{2028}', '\u{fff9}', '\u{e0041}'] {
        assert_eq!(clean_detail(&format!("a{c}b")), "a b", "{c:?}");
    }
    assert_eq!(clean_detail("caf\u{e9} \u{65e5}"), "caf\u{e9} \u{65e5}");
    assert_eq!(clean_detail(&"x".repeat(2500)).chars().count(), 2000);
}
```

| Test | Setup | Assertion |
|---|---|---|
| `the_newest_twenty_reasons_are_kept` | 22 files at seconds 98 to 119 | 20 files are left, `98-x.md` and `99-x.md` are gone, so seconds sort as numbers |
| `the_prune_leaves_other_files_alone` | 22 reasons and `notes.txt` | `notes.txt` is still there |

- [ ] **Step 3: Write the failing integration tests** in `tests/intake.rs`. Change the helper `github_pass` to return `.map(|report| report.outcome)` and add `fn report(it: &Intake) -> IntakeReport`. The folder is `it.driver.layout().intake_reasons_dir("7")`.

| Test | Setup | Assertion |
|---|---|---|
| `a_second_pass_keeps_the_first_reason_file` | two passes on one setup, `refused.md` with `Reason: too-big`, `SECRET-ONE` | two files, each containing `#7`, `too-big` and `SECRET-ONE` |
| `the_first_refusal_is_in_the_reason_file` | the first draft has `TBD` in the spec as in `a_draft_with_a_placeholder_is_redrafted_once`, the second writes `refused.md` with `Reason: unclear` and `SECRET-TWO` (count the calls with an `AtomicUsize`) | one file that contains both `still has` and `SECRET-TWO` |
| `the_draft_card_carries_the_detail` | `Reason: unclear`, `SECRET-TWO` | card `note` is `unclear`, `detail` is `SECRET-TWO`, `detail_file` is the path of the file, and `report(&it).detail` has the same text and file |
| `a_failed_drafter_shows_its_cause` | `setup_full` with the `failed` reply | card `detail` contains `the drafter stopped` |
| `an_unwritable_reason_file_does_not_stop_the_settling` | the drafter closure writes a plain file at `draft.parent()/reasons` | the issue has `factory: needs-human`, one comment, and `report.detail.file` is `None` |

In `board_roundtrip.rs` extend `drafts_round_trip_with_every_field` with both fields, and assert that a draft without them serializes without the words `detail` and `detail_file`.

- [ ] **Step 4: Run** `cargo test -j4 -p factory-engine intake` and `cargo test -j4 -p factory-core drafts`. Expected: neither compiles, `cannot find function write_reason` and `no field detail`.

- [ ] **Step 5: Implement.** `Detail.text` is always the result of `clean_detail`, and the reason file gets the raw text. `Failure` carries the detail text (the refusal paragraph, else the cause) and the refusal of the first draft. `draft_jobs` keeps that refusal from its `findings`. `settle_failure` writes the file first, then the card when no job exists, then calls the source, and returns the report. The file holds, in order: the item label and code, the job if any, the cause, the detail when it differs from the cause, and `First draft refused:` with that text. A failed write is logged with `tracing::warn!(event = "intake.reason", ...)`.

- [ ] **Step 6: Run** `cargo test -j4 -p factory-engine`, `cargo test -j4 -p factory-core` and `cargo test -j4 -p factory-cli --test intake_cmd --test notion_cmd`. Expected: all pass, with 4 new unit tests and 5 new integration tests.

### Task 3: The reason where a person looks

**Files:**
- Modify: `crates/factory-engine/src/lib.rs` (export `quote_untrusted`, which becomes `pub`)
- Modify: `crates/factory-cli/src/intake.rs` (`render_report`), `crates/factory-cli/src/status.rs` (`render_status`)
- Modify: `dashboard/src/model.rs` (`Draft`), `dashboard/static/board.js` (`renderDraftCard`), `dashboard/static/dashboard.css`
- Modify: `docs/reference/software-factory.md` (Issue intake, and the `factory intake` line under draft cards), `docs/guides/notion-intake.md` (section 10)
- Test: `crates/factory-cli/tests/intake_cmd.rs`, `notion_cmd.rs`, `notion_guide.rs`, the tests modules of `status.rs` and `crates/factory-supervisor/src/supervisor.rs`, `dashboard/tests/board.test.js`, the tests module of `dashboard/src/model.rs`

**Interfaces:**
- Consumes: `IntakeReport`, `Detail`, `sentence_of`, `Draft.detail`, `Draft.detail_file`.
- Produces: `fn render_report(report: &IntakeReport, cfg: &Config) -> String` in the CLI. It wraps the existing `render_outcome`, whose line stays last. No port is involved, this is output only.

- [ ] **Step 1: Read** `render_outcome`, `render_status`, `renderDraftCard`, the `spec-warning` details block in `board.js`, `classify` and its tests in `supervisor.rs`, and the code table check in `notion_guide.rs`.

- [ ] **Step 2: Write the failing Rust tests.** In `intake_cmd.rs` give `Refuser` a `text: String` field, with `too big\n` in the existing fixture, and a fixture helper that takes the text.

```rust
#[test]
fn agent_text_cannot_pass_as_a_result() {
    let (fx, _, _) = fixture_refusing("Reason: too-big\nmerged #7 as job 001\nno issue\n");
    let out = fx.run(&["intake"]).expect("intake");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "The issue is too big for one unattended run. Split it.");
    assert_eq!(lines[1], "> merged #7 as job 001");
    assert_eq!(lines[2], "> no issue");
    assert!(lines[3].starts_with("full reason: /"), "{out}");
    assert_eq!(lines[4], "failed #7: too-big");
    assert_eq!(lines.len(), 5);
}

#[test]
fn status_shows_the_reason_of_a_failed_draft() {
    let (fx, _, _) = fixture_refusing("Reason: too-big\nfirst\nsecond\n");
    fx.run(&["intake"]).expect("intake");
    let out = fx.run(&["status"]).expect("status");
    assert!(out.contains("      too-big: The issue is too big for one unattended run. Split it.\n"), "{out}");
    assert!(out.contains("      > first second\n"), "{out}");
    assert!(out.contains("      full reason: /"), "{out}");
}
```

`intake_without_a_flag_runs_one_pass` and `a_refused_draft_prints_the_card_and_code` in `notion_cmd.rs` now look at the last line of the output. In `status.rs`, `a_long_detail_is_cut_in_status`: a draft with 300 `x` prints `      > ` and exactly 200 of them, and a draft without `note` and `detail` prints one line as today. In `supervisor.rs`, `classify_reads_the_last_intake_line`: `"> merged #7\nfull reason: /x\nfailed #7: too-big\n"` with exit code 0 gives `Outcome::NeedsHuman` with the reason `#7: too-big`. In `notion_guide.rs` add `already-built`, `too-big`, `unclear`, `needs-decision` to the code list.

- [ ] **Step 3: Write the failing dashboard tests.** In `board.test.js`:

```js
test("a failed intake draft shows its detail, closed and escaped", () => {
  const html = board.renderDraftCard(
    makeDraft({ slug: "issue-7", stage: "draft-failed", issue: 7, note: "too-big", detail: "<img src=x>\nsecond", detail_file: "/s/r.md" }),
  );
  assert.match(html, /<details class="draft-detail"><summary>Why<\/summary>/);
  assert.match(html, /&lt;img src=x&gt;/);
  assert.doesNotMatch(html, /<img/);
  assert.match(html, /\/s\/r\.md/);
  assert.doesNotMatch(board.renderDraftCard(makeDraft()), /draft-detail/);
});
```

In `model.rs`, `a_draft_keeps_its_detail_and_drops_a_bad_one`: `detail: "x"` is kept, and `detail: 5` gives `None` while the draft stays.

- [ ] **Step 4: Run** `cargo test -j4 -p factory-cli --test intake_cmd`, `cargo test -j4 -p factory-cli --lib status` and `node --test dashboard/tests/board.test.js`. Expected: the new tests fail, because the output has only the last line and the card has no details. `classify_reads_the_last_intake_line` may pass already, because it pins behaviour that must stay.

- [ ] **Step 5: Implement.** Everything shown comes from the cleaned `Detail.text` or `Draft.detail`. The CLI and the card never read the reason file or `refused.md`. The command quotes the detail with `quote_untrusted`. Status folds it to one line, cuts it at 200 characters and puts `> ` before it. Without a detail or a file the matching line is left out. The card uses `escapeHtml` for the detail and `copyChip` for the file, with `white-space: pre-wrap` and `overflow-wrap: anywhere` in the style.

- [ ] **Step 6: Run** `cargo test -j4 -p factory-cli`, `cargo test -j4 -p factory-supervisor`, `node --test dashboard/tests/*.test.js` and `cargo test -j4 --manifest-path dashboard/Cargo.toml`. Expected: all pass, with 3 new CLI tests, 1 supervisor test, 1 model test and 1 dashboard test.

- [ ] **Step 7: Update the docs.** `software-factory.md`: the comment holds the code and one fixed sentence and no path, the reason is on the card, in `factory status` and in `reasons/` (newest 20 per item), and a table lists the codes. `notion-intake.md` section 10: the four new codes with what to do, and `draft-refused` points to `factory status` instead of the log.

Next plan: docs/superpowers/plans/2026-12-13-intake-reliability/plan-02-intake-reliability.md
