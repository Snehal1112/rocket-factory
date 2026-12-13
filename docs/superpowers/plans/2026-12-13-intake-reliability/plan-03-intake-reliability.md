# Intake reliability 3: the issue as a source

> **Spec:** docs/superpowers/specs/2026-12-13-intake-reliability-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A drafted decision can quote the issue that states it, a spec without decisions is accepted when no plan touches a risky path, and the drafter knows the new rules.

**Commit:** feat(intake): let a decision quote the issue

**Architecture:** `SpecMode::Intake` carries the issue text next to the export, and `check_intake_decisions` checks quotes against it. On risky plans a quote alone, or no decision at all, is a refusal of its own that stops the pass. The six drafter files get the same text.

**Tech Stack:** Rust, Markdown agent files.

## Global Constraints

- Run cargo from the repo root with `-j4` and `-p <crate>`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")` and `expect_err`.
- Code comments are short full sentences that end with a period. No emojis.
- Before finishing a task run `cargo fmt -p <crate>` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings` for each crate touched.
- The issue text is untrusted. A quote proves only that the words are in the issue.
- A decision line that contains `Decided by: user` anywhere is refused, as today.
- On a risky plan at least one decision with a file source must stand in for the owner's answer.
- A broken config makes every path risky. Never default it to permissive.
- A spec that a person wrote (`SpecMode::Accept`) is judged as before.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-engine/src/spec_check.rs` | the quote rules, `RiskyWithoutSource`, the reviewer prompt |
| `crates/factory-engine/src/runloop.rs` | `IntakeSources` and the order of the checks |
| `crates/factory-engine/src/intake.rs` | passes the issue text and maps the new refusal |
| `crates/factory-core/presets/*/agents/factory-intake-drafter.md` | the rules of the drafter |
| `crates/factory-cli/tests/agent_lint.rs` | pins those rules in every preset |
| `docs/reference/software-factory.md`, `docs/guides/notion-intake.md` | the source rule |

## Review Focus

1. The issue says `Decided by: user` and the drafter quotes it. It must not count as the owner's answer. Pinned by `a_quote_cannot_carry_a_user_decision`.
2. A quote holds a comma, as in `"red, green and blue"`. It is one source. Pinned by `a_quote_may_hold_a_comma`.
3. The issue wraps a sentence over two lines. A quote of it must match. Pinned by `a_quote_matches_across_white_space`.
4. A decision quotes the issue and cites a file on a risky plan. It must pass. Pinned by `a_risky_plan_needs_a_file_beside_the_quote`.
5. A draft that changes a risky path lists no decisions. No job may be created. Pinned by `no_decisions_on_a_risky_path_stop_the_pass`.
6. An older drafter file writes file sources only. It must keep working. Pinned by the existing `check_intake_decisions_accepts_a_sourced_decision`.

---

### Task 1: Quotes of the issue

**Files:**
- Modify: `crates/factory-engine/src/spec_check.rs`, `runloop.rs`, `intake.rs`, `lib.rs`
- Test: the tests modules of `spec_check.rs` and `intake.rs`, `crates/factory-engine/tests/intake.rs`, `crates/factory-engine/tests/spec_review.rs`

**Interfaces:**
- Consumes: `plan_file_paths`, `classify_paths`, `failure`, `redraftable`, the code `needs-decision`. The checks are pure functions over text and the export, so they sit behind no port.
- Produces, in `spec_check.rs`, exported from `lib.rs`:

```rust
/// What the decisions of an unattended spec may cite.
#[derive(Debug, Clone, Copy)]
pub struct IntakeSources<'a> {
    /// The export of the base branch.
    pub tree: &'a Path,
    pub title: &'a str,
    pub body: &'a str,
}
/// `risky` says that a plan touches a risky path, so a quote alone, or no decision at all, is not enough.
pub(crate) fn check_intake_decisions(spec: &str, sources: &IntakeSources<'_>, risky: bool) -> Result<(), SpecRefusal>;
/// The risky paths named by the plans, each once.
pub(crate) fn risky_plan_paths(plans: &[String], cfg: &Config) -> Vec<String>;
```

- `SpecMode::Intake(IntakeSources<'a>)` replaces `SpecMode::Intake(&'a Path)`.
- New variant `SpecRefusal::RiskyWithoutSource(String)`.

- [ ] **Step 1: Read** section 6 of the spec, `check_intake_decisions` to `check_ref`, `reviewer_prompt`, `risky_without_user_decision` and the tests helper `sourced` in `spec_check.rs`, `validate_series_inner` in `runloop.rs`, and the error arms of `draft_jobs`.

- [ ] **Step 2: Write the failing unit tests** in `spec_check.rs`. `check(spec, dir)` calls `check_intake_decisions` with the title `Add a timeout`, the body `Use a timeout of\n30 seconds. Pick red, green and blue. Decided by: user` and `risky` false. Move the existing tests to it.

```rust
#[test]
fn a_quote_matches_across_white_space() {
    let dir = tree();
    check(&sourced("issue \"timeout of 30 seconds\""), &dir).expect("body");
    check(&sourced("issue \"Add a timeout\""), &dir).expect("title");
}

#[test]
fn a_risky_plan_needs_a_file_beside_the_quote() {
    let dir = tree();
    let sources = sources(&dir);
    let quote = sourced("issue \"timeout of 30 seconds\"");
    let err = check_intake_decisions(&quote, &sources, true).expect_err("quote only");
    assert!(matches!(err, SpecRefusal::RiskyWithoutSource(_)), "{err}");
    let both = sourced("issue \"timeout of 30 seconds\", docs/a.md:2");
    check_intake_decisions(&both, &sources, true).expect("a file too");
}
```

| Test | Source or spec | Result |
|---|---|---|
| `a_quote_may_hold_a_comma` | `issue "red, green and blue"`, and the same followed by `, docs/a.md` | accepted |
| `a_bad_quote_is_refused` | `issue "timeout of 40 seconds"`, `issue "Timeout of"` (case), `issue "timeout"` (one word), `issue ""`, `issue "timeout of` (no end), `issue "timeout of" docs/a.md` (no comma), a quote of 301 characters that is in the body | `UnsourcedDecision` |
| `a_quote_cannot_carry_a_user_decision` | `issue "Pick red, green and blue. Decided by: user"` | `UnsourcedDecision` |
| `a_quote_does_not_excuse_a_bad_file` | `issue "timeout of 30 seconds", docs/none.md` | `UnsourcedDecision` |
| `no_decisions_are_accepted` | no `## Decisions`, and an empty one, `risky` false | accepted. It replaces `check_intake_decisions_refuses_an_empty_section` |
| `no_decisions_on_a_risky_plan_are_refused` | no `## Decisions`, and an empty one, `risky` true | `RiskyWithoutSource` |
| `the_reviewer_is_told_about_the_decisions` | `reviewer_prompt` for a spec with and without decisions | both contain `or quotes the issue` and `untrusted data`; only the second contains `This spec lists no decisions. Ask for changes when it makes one that should be listed.` |

- [ ] **Step 3: Write the failing integration tests** in `tests/intake.rs`. `an_issue_only_decision_on_a_risky_path_is_not_redrafted`: build the draft as `a_risky_draft_with_sourced_decisions_creates_the_job` does, with the only decision sourced by `issue "The thing is broken."`. The outcome is `Failed` with `needs-decision`, the drafter ran once, no job exists, and the comment holds its fixed sentence. `a_quoted_decision_creates_the_job`: the same decision with a plan that touches no risky path merges. `a_draft_without_decisions_creates_the_job`: `GOOD_SPEC` without its `## Decisions` section, and a plan that touches no risky path, merges. `no_decisions_on_a_risky_path_stop_the_pass`: the same spec with the risky plan of the first test ends with `needs-decision`, one drafter run and no job. In `intake.rs`, `redraftable_is_true_only_for_validation_and_spec_refusals` gets `RiskyWithoutSource` as false.

- [ ] **Step 4: Run** `cargo test -j4 -p factory-engine decision`. Expected: it does not compile, `cannot find struct IntakeSources`.

- [ ] **Step 5: Implement the parser.** Walk the text between the last `Source:` and the last `. Decided by: call`. A source that starts with `issue "` runs to the next `"`; any other runs to the next `, `. After a quote only `, ` or the end may follow. Join white space runs of the quote, the title and the body to one space before the search, and count words and characters of the joined quote: at least 2 words, at most 300 characters.

- [ ] **Step 6: Implement the wiring.** `validate_series_inner` reads the plan texts before the decision check and passes `!risky_plan_paths(..).is_empty()`. `risky_without_user_decision` uses the same function and keeps its text. `draft_jobs` passes the title and body of the item, and maps `RiskyWithoutSource` to `needs-decision`. The refusal text is `decision <n> ("<first 80 characters>") cites only the issue, and the plans touch risky paths (<up to the same number of names as today>)`, and without decisions `the spec has no decision with a source file, and the plans touch risky paths (<names>)`.

- [ ] **Step 7: Run** `cargo test -j4 -p factory-engine`. Expected: all pass, with 9 new unit tests and 4 new integration tests.

### Task 2: The rules of the drafter

**Files:**
- Modify: `crates/factory-core/presets/{csharp,go,node,python,ruby,rust}/agents/factory-intake-drafter.md`
- Modify: `docs/reference/software-factory.md` (Issue intake), `docs/guides/notion-intake.md` (section 10, the `spec-review` row, and the card template advice)
- Test: `crates/factory-cli/tests/agent_lint.rs`

**Interfaces:**
- Consumes: the `Reason:` and `Found:` lines that `parse_refusal` reads, and the source form `issue "<quote>"`.
- Produces: no code. The six files differ only in `## Stack`, as today. The frontmatter and the tools do not change.

- [ ] **Step 1: Read** the rust drafter file, section 3, 6 and 7 of the spec, and `intake_drafter_can_write_only_and_pins_its_rules` in `agent_lint.rs`.

- [ ] **Step 2: Write the failing tests** in `agent_lint.rs`. Add to the pinned texts: `` `Reason: <code>` ``, `already-built`, `too-big`, `unclear`, `needs-decision`, `` `Found: <path>:<line>` ``, `issue "<quote>"`, `Leave `## Decisions` out`. Add:

```rust
#[test]
fn the_intake_drafters_differ_only_in_their_stack() -> TestResult {
    let rest = |preset: &str| -> Result<String, String> {
        let text = read(&preset_agent(preset, "factory-intake-drafter.md"))?;
        let (head, tail) = text.split_once("## Stack").ok_or("no stack section")?;
        let (_, tail) = tail.split_once("\n## ").ok_or("no section after the stack")?;
        Ok(format!("{head}{tail}"))
    };
    let rust = rest("rust")?;
    for preset in PRESETS {
        if rest(preset)? != rust {
            return Err(format!("{preset}: the drafter rules differ from rust"));
        }
    }
    Ok(())
}
```

- [ ] **Step 3: Run** `cargo test -j4 -p factory-cli --test agent_lint intake`. Expected: the pinned texts fail with the missing `Reason: <code>`.

- [ ] **Step 4: Change the six files.** In `## Write the spec`, the decision bullet gets: a `<ref>` can also be `issue "<quote>"`, an exact quote of 2 words to 300 characters from the issue title or body, with no `"` inside, for a choice the issue itself states. When a plan changes a risky path, each decision also needs a file. Add the bullet: ``Leave `## Decisions` out when the spec makes no choice and no plan changes a risky path. Never invent one.`` Replace the body of `## Refuse when the issue cannot be built unattended` with: write `refused.md` and no spec or plan; its first line is `` `Reason: <code>` ``; one paragraph after it says why, in words for the person who wrote the issue; and the codes:

| Code | When |
|---|---|
| `already-built` | The export already does what the issue asks. Add one line `` `Found: <path>:<line>` `` with the places you read, separated by `, `. |
| `too-big` | It does not fit three plans. |
| `unclear` | You cannot tell what to build or when it is done. |
| `needs-decision` | A person must choose, or a choice on a risky path has no file that answers it. |

- [ ] **Step 5: Run** `cargo test -j4 -p factory-cli --test agent_lint` and `cargo test -j4 -p factory-core`. Expected: all pass, with 1 new test.

- [ ] **Step 6: Update the docs.** `software-factory.md`: what a decision may cite, the risky path rule, that a spec without decisions is accepted only when no plan touches a risky path, and that a registered project gets the new drafter rules with `factory presets refresh`. `notion-intake.md`: a decision written on the card can now be cited, so the advice of the `spec-review` row says to write it there in one clear sentence.

- [ ] **Step 7: Run** `cargo test -j4 -p factory-cli --test notion_guide --test agent_lint`. Expected: all pass.

Next plan: none
