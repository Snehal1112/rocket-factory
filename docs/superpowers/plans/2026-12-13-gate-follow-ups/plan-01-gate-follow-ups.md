# Gate follow-ups 1: gates tell the truth

> **Spec:** docs/superpowers/specs/2026-12-13-gate-follow-ups-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A gate line says what the gate really checked, and a gate that covered part of the change says so.

**Commit:** fix(gates): say what each gate checked

**Architecture:** The test rule becomes one pure function in `factory-core` that returns what it found. The check plan records which paths each format and lint command covers, so the engine can name the rest. Only part 1 of the spec is in scope.

**Tech Stack:** Rust.

## Global Constraints

- Run cargo from the repo root with `-j4` and `-p <crate>`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")`.
- Code comments are short full sentences that end with a period. No emojis.
- Before finishing a task run `cargo fmt -p <crate>` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings` for each crate touched.
- No `Cargo.toml` changes and no new files in `crates/`.
- The gate record format does not change, and neither do the `format` and `lint` entries in a job's reviews.
- No code change here may park a job that merges today. With `require_tests = true` the stricter test rule may park, as that setting asks.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-core/src/gate.rs`, `lib.rs` | the test rule and the uncovered paths of one gate |
| `crates/factory-checks/src/plan.rs` | the paths each gate command covers |
| `crates/factory-engine/src/checks_stage.rs` | the `no-tests`, `format` and `lint` lines |
| `crates/factory-engine/src/gate_record.rs`, `permissions.rs`, `build.rs`, `recover.rs`, `review.rs` | the other detail lines |
| `docs/reference/software-factory.md` | the rules and the details |

## Review Focus

1. A renamed test file with no added line. It is not a new test, so it must not count. Pinned by `a_test_file_needs_an_added_line`.
2. A marker on an added line whose content starts with `++`. The line `+++it("x")` inside a hunk is content, not a file header. Pinned by `content_that_looks_like_a_header_is_read`.
3. A diff whose paths git quotes, such as a file name with a space or an accent. The file must still be recognised. Pinned by `quoted_and_spaced_paths_are_read`.
4. A job with only docs and exempt files next to one linted crate. The gate must stay `pass`. Pinned by `docs_and_unchecked_paths_are_not_uncovered`.
5. A job with no spec file. The guard must count two files, not three. Pinned by `the_builder_guard_counts_the_files_that_exist`.

---

### Task 1: The no-tests rule

**Files:**
- Modify: `crates/factory-core/src/gate.rs`, `crates/factory-core/src/lib.rs`, `crates/factory-core/src/preset.rs` (its tests call the old function)
- Modify: `crates/factory-engine/src/checks_stage.rs`
- Modify: `docs/reference/software-factory.md` (the `no-tests` bullet), `docs/reference/project-toml-reference.md` (`test_markers`, `test_paths`)
- Test: the tests modules of `gate.rs` and `checks_stage.rs`, `crates/factory-engine/tests/gate_record.rs`

**Interfaces:**
- Produces: `pub fn added_test_files(diff_text: &str, config: &Config) -> Vec<String>` in `gate.rs`, exported from `factory-core`. It returns the files that hold an added test, in diff order, each once. It replaces `has_test_marker` and `has_test_path`, which are removed with their callers changed.
- Produces: `no_tests_added(paths: &[String], diff_text: Option<&str>, config: &Config) -> bool` keeps its signature. The rule is pure, so it needs no port.

- [ ] **Step 1: Read** `gate.rs`, the callers in `checks_stage.rs` and `preset.rs`, and how `diff_to_files` in `crates/factory-git/src/diff.rs` writes the file headers.

- [ ] **Step 2: Write the failing tests** in `gate.rs`. One full example, the rest share its shape:

```rust
/// A diff of one file with one hunk. `body` holds whole lines with their prefix.
fn one_file(path: &str, body: &str) -> String {
    format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1,9 +1,9 @@\n{body}")
}

#[test]
fn a_marker_counts_only_as_a_whole_word() {
    for line in ["commit(x);", "wait(x);", "latest(x);", "a.test(x);", "my_it(x);"] {
        let diff = one_file("src/a.ts", &format!("+  {line}\n"));
        assert!(added_test_files(&diff, &cfg()).is_empty(), "{line}");
    }
    for line in ["it(\"works\", () => {});", "test(\"x\");", "x; describe(\"a\");", "#[test]", "a #[test]", "func TestThing(t *testing.T) {"] {
        let diff = one_file("src/a.ts", &format!("+  {line}\n"));
        assert_eq!(added_test_files(&diff, &cfg()), ["src/a.ts"], "{line}");
    }
}
```

| Test | Input | Result |
|---|---|---|
| `a_second_match_on_the_line_is_found` | `src/a.ts`, `+commit(it("x"))` | `["src/a.ts"]` |
| `a_marker_in_a_doc_is_not_a_test` | `docs/a.md`, `+#[test]` | empty |
| `a_test_file_needs_an_added_line` | `a/tests/b.rs` with only `-let x = 1;`; then a rename header with no hunk | empty for both |
| `an_added_line_in_a_test_file_counts` | `a/tests/b.rs`, `+let x = 1;` | `["a/tests/b.rs"]` |
| `removed_and_context_lines_never_count` | `src/a.rs`, `-#[test]` and ` #[test]` | empty |
| `content_that_looks_like_a_header_is_read` | `src/a.ts`, body `+++it("x")` inside the hunk | `["src/a.ts"]` |
| `quoted_and_spaced_paths_are_read` | `src/a b.ts`, and a header in git's quoted form for `src/é.ts`, each with `+it("x")` | one file each, non-empty |
| `configured_markers_use_the_same_word_rule` | `test_markers = ["spec("]`: `+inspec(x)`, then `+spec(x)` | empty, then `["src/a.ts"]` |
| `every_file_is_listed_once_in_order` | two files with two tests each | both paths, once each |

Move the cases of the removed functions' tests over: the default and configured `test_paths`, case and `./` handling, and the preset markers in `preset.rs` (`+def contest():` stays no test).

In `checks_stage.rs` the existing `no_tests_added` tests keep their results with diffs built as above, so a test path needs an added line. An unreadable diff still counts as no test.

In `tests/gate_record.rs`: `the_no_tests_gate_names_what_it_found` asserts `pass` with `test added in tests/a.rs` for one file, `test added in tests/a.rs, +1 more` for two, and `no code changed` for a docs-only job.

- [ ] **Step 3: Run them to see them fail**

Run: `cargo test -j4 -p factory-core gate::`
Expected: FAIL, `cannot find function 'added_test_files' in this scope`.

- [ ] **Step 4: Implement.** Take the hunk sizes from each `@@` line to tell content from headers. Take the path from the `+++ ` header, without `b/`, and undo git's quotes. A file with an added line counts when it is under a test path, or when it is a code path by `code_paths_of` and the line holds a marker. A marker whose first character is a letter, a digit or `_` matches only when the character before it is not a letter, a digit, `_` or `.`; check every match on the line, not only the first.

- [ ] **Step 5: Update the docs** with the new rule, and say that a marker in a comment still counts.

- [ ] **Step 6: Run the tests**

Run: `cargo test -j4 -p factory-core` and `cargo test -j4 -p factory-engine`
Expected: PASS, 0 failed.

---

### Task 2: Format and lint name what they did not cover

**Files:**
- Modify: `crates/factory-checks/src/plan.rs`, `crates/factory-core/src/gate.rs`, `crates/factory-core/src/lib.rs`, `crates/factory-engine/src/checks_stage.rs`
- Modify: `docs/reference/software-factory.md` (the format and lint paragraph and the gate record part)
- Test: the tests modules of `plan.rs` and `gate.rs`, `crates/factory-engine/tests/gate_record.rs`

**Interfaces:**
- Produces: `CheckPlan.gate_paths: BTreeMap<String, BTreeSet<String>>`, the changed paths covered by each gate (`format`, `lint`). A path is covered when a valid command of that gate was planned for it, by the same per-path rule that fills `covered` today.
- Produces: `CheckPlan.changed: Vec<String>`, the changed paths the plan was made for.
- Produces: `pub fn gate_uncovered(paths: &[String], covered: Option<&BTreeSet<String>>, config: &Config) -> Vec<String>` in `gate.rs`: the code paths that are neither covered nor matched by `unchecked_paths`. No new port is needed.

- [ ] **Step 1: Read** `plan_checks_in`, `uncovered_paths` and `gate_checks_run`.

- [ ] **Step 2: Write the failing tests.** The engine tests use a fixture with the files `crates/a/src/lib.rs` and `crates/b/src/lib.rs`, as `fixture_with_gates` in `tests/multi_review.rs` sets its commands.

| Test | Where | Assertions |
|---|---|---|
| `a_plan_records_the_paths_of_each_gate` | `plan.rs` | a rule on `crates/a/**` with `lint` and a rule on `crates/*/**` with `format`: `gate_paths["lint"]` holds only `crates/a/src/lib.rs`, `gate_paths["format"]` holds both |
| `a_path_without_a_crate_is_not_covered_by_a_crate_command` | `plan.rs` | a `{crate}` lint rule on `**` does not cover `build.rs` |
| `docs_and_unchecked_paths_are_not_uncovered` | `gate.rs` | `docs/a.md`, and `LICENSE` listed in `unchecked_paths`, are left out; `src/a.rs` stays |
| `a_partly_linted_change_gives_a_note` | `tests/gate_record.rs` | the `lint` line is `note`, its detail ends `; not covered: crates/b/src/lib.rs`, the board's `reviews["lint"]` is `pass`, and the stage goes on to review |
| `full_coverage_stays_pass_and_no_command_stays_skipped` | `tests/gate_record.rs` | `pass` with the bare commands; `skipped` with `no lint command` |
| `a_failed_lint_stays_fail_when_paths_are_uncovered` | `tests/gate_record.rs` | `fail`, and no `not covered` in the detail |

- [ ] **Step 3: Run them to see them fail**

Run: `cargo test -j4 -p factory-checks gate`
Expected: FAIL, `no field 'gate_paths' on type 'CheckPlan'`.

- [ ] **Step 4: Implement.** List at most five paths through `capped_list`. Put the uncovered paths after `; not covered: `. The setup failure lines stay as they are.

- [ ] **Step 5: Update the docs** with the result table of the spec's part 1.

- [ ] **Step 6: Run the tests**

Run: `cargo test -j4 -p factory-checks`, `cargo test -j4 -p factory-core`, `cargo test -j4 -p factory-engine`
Expected: PASS, 0 failed.

---

### Task 3: Details that say what was checked

**Files:**
- Modify: `crates/factory-engine/src/gate_record.rs`, `permissions.rs`, `build.rs`, `recover.rs`, `review.rs`
- Modify: `docs/reference/software-factory.md` (the gate record part)
- Test: `crates/factory-engine/tests/gate_record.rs`, `crates/factory-cli/tests/draft_cards.rs`, the tests module of `build.rs`

**Interfaces:**
- Consumes: `Engine::gate`, `GateResult::Note`, `short_sha`.
- Produces: `fn cap_gate(changed: usize, cap: usize) -> (GateResult, String)` in `build.rs`. The other changes are text only. No port is touched.

- [ ] **Step 1: Read** every place that writes one of the seven lines, and `Validated` in `runloop.rs`.

- [ ] **Step 2: Write the failing tests.**

| Test | Assertions |
|---|---|
| `cap_gate_notes_a_diff_close_to_the_cap` (`build.rs`) | `(3199, 4000)` gives `pass`, `3199 / 4000 lines`; `(3200, 4000)` and `(4000, 4000)` give `note`, ending `, close to the cap`; `(0, 0)` gives `pass` |
| `a_fix_round_names_itself` (`gate_record.rs`) | round 1 is `whole plan`; after a review with changes, round 2 is `fix round 2` |
| `a_resumed_first_round_is_not_a_fix_round` (`gate_record.rs`) | a per-task job in round 1 keeps `task 3 of 3` |
| `the_builder_guard_counts_the_files_that_exist` (`gate_record.rs`) | `3 guarded files unchanged`; without `spec.md`, `2 guarded files unchanged` |
| `the_machine_gate_shows_the_limit` (`gate_record.rs`) | free 9000 and a limit of 2048 give `free 9000 MiB, limit 2048 MiB`; a limit of 0 gives an empty detail, as today |
| `a_reused_final_gate_names_the_head` (`gate_record.rs`) | `reused the checks run on <short head>`, with the job's head |
| `new_writes_spec_gates_into_every_job_of_a_series` (exists in `draft_cards.rs`, extend it) | `spec-review` is `approved, review ` plus the first 8 characters of the review file's name |
| `the_spec_check_names_its_first_warning` (`draft_cards.rs`) | a plan with a lint warning gives a detail that starts `1 plan warnings, ` and ends `; first: <that warning>` on one line; no warning gives no `first` |

A waived spec review (`--accept-spec`) reads `not approved, review 1a2b3c4d`.

- [ ] **Step 3: Run them to see them fail**

Run: `cargo test -j4 -p factory-engine --test gate_record`
Expected: FAIL in the new tests, which show the old texts.

- [ ] **Step 4: Implement.** A fix round is a build with `round` above 1. Near the cap means `changed * 5 >= cap * 4` with a cap above 0. Put a warning on one line before it is stored. The first warning is the first plan warning, else the decision warning.

- [ ] **Step 5: Update the docs** where they quote an old detail.

- [ ] **Step 6: Run the tests**

Run: `cargo test -j4 -p factory-engine` and `cargo test -j4 -p factory-cli`
Expected: PASS, 0 failed.

Next plan: docs/superpowers/plans/2026-12-13-gate-follow-ups/plan-02-gate-follow-ups.md
