# Gate truth fixes 1: read what git changed

> **Spec:** docs/superpowers/specs/2026-12-13-gate-truth-fixes-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** The no-tests gate finds the tests git says were added, and a `format` or `lint` line always shows what it left out.

**Commit:** fix(gates): read added tests from git

**Architecture:** `factory-git` returns the added lines of each file as data, with moves recognised. `factory-core` keeps the pure rule on that data, and its diff text parser is deleted. The engine joins the two in one helper that both the checks stage and the review stage use.

**Tech Stack:** Rust, git2 0.19.

## Global Constraints

- Run cargo from the repo root with `-j4` and `-p <crate>`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")` and `expect_err`.
- Code comments are short full sentences that end with a period. No emojis.
- Before finishing a task run `cargo fmt -p <crate>` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings` for each crate touched.
- No `Cargo.toml` changes. The only new file is `crates/factory-git/tests/added_lines.rs`.
- `tree_diff`, `changed_paths`, `diff_to_files` and `diff_counts` keep their behaviour: a move still lists both paths, and the reviewer's diff, the diff cap and the risk rules do not change.
- `CheckPlan::unplanned` and the `no-checks` gate keep their behaviour.
- The gate record format and the `format` and `lint` entries in a job's reviews do not change.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-git/src/diff.rs`, `lib.rs` | `AddedLines` and `Repo::added_lines` |
| `crates/factory-git/tests/added_lines.rs` | its tests on real repositories |
| `crates/factory-core/src/gate.rs` | the test rule on data, the built-in lists |
| `crates/factory-engine/src/checks_stage.rs`, `review.rs` | one helper for both stages, the `format` and `lint` lines |
| `crates/factory-checks/src/plan.rs` | the paths a `{dependents}` gate command covers |
| `docs/reference/software-factory.md`, `project-toml-reference.md` | the rules and the lists |

## Review Focus

1. A Latin-1 file next to a new test. The test must be found. Pinned by `a_latin1_file_does_not_hide_a_test`.
2. A job that edits code and moves a test file unchanged. It added no test, and the reviewer must hear the same. Pinned by `a_moved_test_is_not_an_added_test`.
3. A project in a subfolder with its own `test_paths`. The setting must match the path inside the project. Pinned by `a_subfolder_project_matches_its_own_test_paths`.
4. A lint command list longer than 300 characters. The uncovered path must still be readable. Pinned by `a_long_lint_line_keeps_the_uncovered_paths`.
5. A file name with a quote, an accent or a control character. The real name must come back. Pinned by `odd_file_names_are_returned_as_they_are`.

---

### Task 1: Added lines from git

**Files:**
- Modify: `crates/factory-git/src/diff.rs`, `crates/factory-git/src/lib.rs` (export `AddedLines`)
- Create: `crates/factory-git/tests/added_lines.rs`

**Interfaces:**
- Consumes: `Repo::tree_diff(&self, base: &str, head: &str) -> Result<Diff<'_>>` in `repo.rs`, which stays as it is.
- Produces, exported from `factory-git`:

```rust
/// The added lines of one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedLines {
    /// The new path, relative to the repository root.
    pub path: String,
    /// The added lines without their line ending.
    pub lines: Vec<String>,
}

impl Repo {
    /// The added lines between two commits, per file, in diff order. A moved file gives only its new lines.
    pub fn added_lines(&self, base: &str, head: &str) -> Result<Vec<AddedLines>>;
}
```

- [ ] **Step 1: Read** `crates/factory-git/src/diff.rs`, `tree_diff` and `paths_of` in `crates/factory-git/src/repo.rs`, and `Fixture`, `commit_files` and `job_branch` in `crates/factory-git/tests/common/mod.rs`.

- [ ] **Step 2: Write the failing tests** in `crates/factory-git/tests/added_lines.rs`. Start the file with `mod common;`. `commit_files` takes only text, so write a small local helper that writes bytes, removes paths, stages everything and commits, and returns the sha: `fn commit(fx: &Fixture, write: &[(&str, &[u8])], remove: &[&str]) -> String`. Use it for every commit in this file. Full example:

```rust
#[test]
fn a_moved_and_edited_file_gives_only_its_new_lines() {
    let fx = Fixture::new();
    let body: String = (1..=10).map(|n| format!("line {n}\n")).collect();
    let base = commit(&fx, &[("tests/a.rs", body.as_bytes())], &[]);
    let edited = format!("{body}new line\n");
    let head = commit(&fx, &[("tests/b.rs", edited.as_bytes())], &["tests/a.rs"]);
    let added = fx.repo().added_lines(&base, &head).expect("added lines");
    assert_eq!(
        added,
        [AddedLines { path: "tests/b.rs".into(), lines: vec!["new line".into()] }]
    );
}
```

The others share its shape:

| Test | Change between base and head | Assertion |
|---|---|---|
| `added_lines_lists_new_lines_per_file` | `a.txt` goes from `one\n` to `one\ntwo\n`, new `b.txt` with `x\r\ny` (no newline at the end) | `a.txt` with `["two"]`, then `b.txt` with `["x", "y"]` |
| `a_pure_move_has_no_added_lines` | the 10-line `tests/a.rs` moves to `tests/b.rs` unchanged | the result is empty |
| `a_latin1_file_does_not_hide_the_others` | new `data.csv` with `b"caf\xe9\n"`, new `z.rs` with `#[test]\n` | two entries; `data.csv` has the line `"caf\u{fffd}"`, `z.rs` has `["#[test]"]` |
| `binary_and_deleted_files_are_left_out` | new `x.bin` with `b"\0\x01\n"`, `gone.txt` removed, new `k.txt` with `k\n` | only `k.txt` |
| `odd_file_names_are_returned_as_they_are` | new files `é.ts`, `a b.ts`, `q"t.ts`, `bell\u{7}.ts`, each with `x\n` | the set of paths equals those four names |
| `mnemonic_prefixes_do_not_change_the_paths` | `diff.mnemonicPrefix` set to `true` in the fixture repository's own config, then new `docs/b.txt` with `x\n` | the only path is `docs/b.txt` |
| `changed_paths_still_lists_both_sides_of_a_move` | the pure move above | `changed_paths` gives `["tests/a.rs", "tests/b.rs"]` |

- [ ] **Step 3: Run** `cargo test -j4 -p factory-git --test added_lines`. Expected: it does not compile, `unresolved import factory_git::AddedLines`.

- [ ] **Step 4: Implement `added_lines`** in `diff.rs` and export `AddedLines` in `lib.rs`. Call `find_similar` with `DiffFindOptions` that turn renames on and keep git2's default threshold, on the diff this function got from `tree_diff`. Read the path from the delta's new file and the lines from the `+` origin lines of `Diff::foreach` or `Diff::print`. Convert both with `from_utf8_lossy`. Cut one `\n` and then one `\r` from the end of a line. A file without added lines gets no entry.

- [ ] **Step 5: Run** `cargo test -j4 -p factory-git --test added_lines`. Expected: 8 passed. Then `cargo test -j4 -p factory-git`. Expected: all pass.

### Task 2: The no-tests rule on git data

**Files:**
- Modify: `crates/factory-core/src/gate.rs`, `crates/factory-core/src/preset.rs` (its tests only)
- Modify: `crates/factory-engine/src/checks_stage.rs`, `crates/factory-engine/src/review.rs`
- Modify: `docs/reference/software-factory.md` (the `no-tests` bullet), `docs/reference/project-toml-reference.md` (`test_paths`, `test_markers`, the built-in lists)
- Test: the tests modules of `gate.rs`, `preset.rs` and `checks_stage.rs`, `crates/factory-engine/tests/gate_record.rs`

**Interfaces:**
- Consumes: `Repo::added_lines(&self, base: &str, head: &str) -> Result<Vec<AddedLines>>` from the factory-git deliverable, with public fields `path: String` and `lines: Vec<String>`. Also `Repo::scoped_paths(&self, paths: &[String]) -> Vec<String>`.
- Produces in `gate.rs`, replacing the version that takes diff text: `pub fn added_test_files(added: &[(String, Vec<String>)], config: &Config) -> Vec<String>`. It returns the files that hold an added test, in input order. The rule is pure, so it needs no port.
- Produces in `checks_stage.rs`: `pub(crate) fn added_tests(&self, base: &str, head: &str) -> Result<Vec<String>, EngineError>` on `Engine`, and `pub(crate) fn no_tests_added(paths: &[String], tests: &[String], config: &Config) -> bool`. Git is the concrete `factory_git::Repo`, so there is no port for it.

- [ ] **Step 1: Read** `gate.rs`, `checks_stage.rs` (`test_files_of`, `no_tests_added`, `test_added_detail`, `checks_stage`), `review.rs` around `no_tests_added`, and `write_effect`, `no_tests_line` and `lines_of` in `crates/factory-engine/tests/gate_record.rs`.

- [ ] **Step 2: Write the failing unit tests.** In `gate.rs`, the helper `found(path, line, config)` builds the new input, `&[(path.to_string(), vec![line.to_string()])]`, and the existing marker and path tests keep their assertions through it. Delete the tests that only cover the parser: `content_that_looks_like_a_header_is_read`, `quoted_and_spaced_paths_are_read`, `a_hunk_without_a_count_still_ends`, `removed_and_context_lines_never_count`. `a_test_file_needs_an_added_line` becomes a test on an entry with an empty line list. `every_file_is_listed_once_in_order` uses two entries with two marker lines each. In `preset.rs` only the helper `added` changes. New tests:

```rust
#[test]
fn a_dotted_test_call_from_the_list_counts() {
    for line in [
        "Deno.test(\"x\", () => {});",
        "test.describe(\"x\", () => {});",
        "QUnit.test('x', f);",
    ] {
        assert_eq!(found("src/a.ts", line, &cfg()), ["src/a.ts"], "{line}");
    }
}

#[test]
fn a_regex_test_call_does_not_count() {
    for line in ["regex.test(x);", "/a/.test(x);", "MyDeno.test(x);"] {
        assert!(found("src/a.ts", line, &cfg()).is_empty(), "{line}");
    }
}

#[test]
fn a_doc_folder_listed_as_code_can_hold_tests() {
    let mut c = cfg();
    assert!(found(".claude/tests/h.py", "x", &c).is_empty());
    c.code_paths = vec![".claude/**".into()];
    assert_eq!(found(".claude/tests/h.py", "x", &c), [".claude/tests/h.py"]);
    assert!(found("docs/tests/a.md", "x", &c).is_empty());
}
```

`the_default_test_paths_cover_javascript_and_tests_rs` asserts `found(path, "x", &cfg()) == [path]` for `web/a.test.js`, `web/a.test.jsx`, `web/a.test.mjs`, `web/a.spec.js`, `web/a.spec.jsx`, `web/a.spec.mjs`, `web/a.spec.tsx`, `main_test.ts` and `src/agent/tests.rs`, and an empty result for `src/contests.rs` and `web/latest.js`.

In `checks_stage.rs`, the tests of `no_tests_added` pass the test file list directly. `an_unreadable_diff_counts_as_no_test` is deleted, because that case is gone.

- [ ] **Step 3: Write the failing engine tests** in `crates/factory-engine/tests/gate_record.rs`. They run the real build, checks and review stages. A builder effect creates parent folders and can write bytes. `commit_file(&fx.main, ...)` puts the old files on the base branch before the build. Full example:

```rust
#[test]
fn a_moved_test_is_not_an_added_test() {
    let mut fx = Fixture::new();
    fx.config.gate_record = true;
    common::commit_file(&fx.main, "tests/a.rs", "#[test]\nfn a() {}\n");
    let effect: Effect = Box::new(|spec| {
        let at = |p: &str| spec.cwd.join(p);
        std::fs::rename(at("tests/a.rs"), at("tests/b.rs")).expect("move");
        std::fs::create_dir_all(at("src")).expect("mkdir");
        std::fs::write(at("src/l.rs"), "fn l() {}\n").expect("write");
        "done".to_string()
    });
    let runner = scripted(vec![effect]);
    fx.engine(&runner).build_stage().expect("build");
    fx.engine(&runner).checks_stage().expect("checks");
    let lines = lines_of(&fx, GateKey::NoTests);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].result, GateResult::Note);
    let reviewer = scripted(vec![Box::new(|_| "fine\nVERDICT: APPROVE".to_string())]);
    fx.engine(&reviewer).review_stage().expect("review");
    let prompt = reviewer.last_spec().expect("reviewer spec").prompt;
    assert!(prompt.contains("No test was added in this job."), "{prompt}");
}
```

| Test | Setup | Assertion |
|---|---|---|
| `a_moved_test_with_a_new_line_is_an_added_test` | as above, and the moved file also gets the line `// more` | `Pass`, detail `test added in tests/b.rs` |
| `a_latin1_file_does_not_hide_a_test` | the builder writes `src/l.rs`, `tests/b.rs` and `src/f.csv` with `b"caf\xe9\n"` | `Pass`, detail `test added in tests/b.rs`, and the reviewer prompt does not contain `No test was added in this job.` |
| `a_subfolder_project_matches_its_own_test_paths` | `commit_file(&fx.main, "apps/web/index.txt", "web\n")`, `fx.repo = Repo::open(&fx.main).expect("open").with_scope("web", Path::new("apps/web"))`, `test_paths = ["spec/**"]`; the builder's `spec.cwd` is already `apps/web`, and it writes `lib/a.rb` and `spec/a.rb` there | `Pass`, detail `test added in spec/a.rb`, and the reviewer prompt does not contain the line |

- [ ] **Step 4: Run** `cargo test -j4 -p factory-core gate`. Expected: it does not compile, `mismatched types` in the calls of `added_test_files`.

- [ ] **Step 5: Implement the rule** in `gate.rs`. Delete `hunk_sizes`, `header_path`, `unquote` and the diff text loop. Add the three markers and the nine path globs of the spec's table to the built-in lists. A doc path under a test path counts only when `config.code_paths` is not empty and matches it. `holds_marker` does not change.

- [ ] **Step 6: Implement the engine side.** `added_tests` calls `self.repo.added_lines(base, head)` with `map_err(git_err)`, turns the paths into project paths with `scoped_paths`, and calls `added_test_files`. The checks stage uses the range from `job_range`, and no longer writes a diff file, because it only read the text. The review stage passes `whole_base` and `head`, and keeps its own `diff_to_files` call for the reviewer. `test_files_of` is deleted.

- [ ] **Step 7: Run** `cargo test -j4 -p factory-core` and `cargo test -j4 -p factory-engine`. Expected: all pass, with the 4 new engine tests and the 4 new `gate.rs` tests among them.

- [ ] **Step 8: Update the docs.** In the `no-tests` bullet of `software-factory.md`: the added lines come from git, a moved file counts only for its new lines, paths are relative to the project folder, and `test.describe(`, `Deno.test(` and `QUnit.test(` count while `regex.test(` does not. In `project-toml-reference.md`: the two built-in lists get the new entries, and `test_paths` says that a doc path counts only when `code_paths` lists it.

### Task 3: Coverage lines that keep their reason

**Files:**
- Modify: `crates/factory-checks/src/plan.rs`
- Modify: `crates/factory-engine/src/checks_stage.rs` (`gate_checks_run`)
- Modify: `docs/reference/software-factory.md` (the `format` and `lint` table and the sentence above it)
- Test: the tests module of `plan.rs`, `crates/factory-engine/tests/gate_record.rs`

**Interfaces:**
- Consumes: `CheckPlan::gate_paths: BTreeMap<String, BTreeSet<String>>`, `gate_uncovered(paths, covered, config)` and `capped_list(names)`, all as they are.
- Produces: no new name. A `format` or `lint` note reads `not covered: <paths>; <commands>`. The plan is pure data, so it needs no port.

- [ ] **Step 1: Read** `plan_checks_in` with the test helpers `ws`, `cfg_of` and `gate_rule` in `plan.rs`, `dependents` in `workspace.rs`, `gate_checks_run` in `checks_stage.rs`, and `two_crates` and `run_two_crates` in `gate_record.rs`.

- [ ] **Step 2: Write the failing plan tests** in `plan.rs`:

```rust
#[test]
fn a_dependents_command_does_not_cover_the_changed_crate() {
    let mut c = cfg_of(gate_rule(&[], &[], &["cargo clippy -j4 -p {dependents}"]));
    c.checks[0].paths = vec!["**".into()];
    let changed = paths(&["crates/core/src/a.rs"]);
    let plan = plan_checks_in(&changed, &c, Some(&ws()));
    assert!(plan.gate_of("cargo clippy -j4 -p app").is_some());
    let covered = plan.gate_paths.get("lint");
    assert!(covered.is_none_or(|p| p.is_empty()), "{covered:?}");
    assert!(plan.unplanned.is_empty(), "no-checks keeps its rule");
}

#[test]
fn a_changed_crate_that_is_also_a_dependent_is_covered() {
    let mut c = cfg_of(gate_rule(&[], &[], &["cargo clippy -j4 -p {dependents}"]));
    c.checks[0].paths = vec!["crates/core/**".into()];
    let changed = paths(&["crates/core/src/a.rs", "crates/app/src/b.rs"]);
    let plan = plan_checks_in(&changed, &c, Some(&ws()));
    let lint = &plan.gate_paths["lint"];
    assert!(lint.contains("crates/app/src/b.rs"), "{lint:?}");
    assert!(!lint.contains("crates/core/src/a.rs"), "{lint:?}");
}
```

- [ ] **Step 3: Write the failing engine tests** in `gate_record.rs`.

| Test | Setup | Assertion |
|---|---|---|
| `a_partly_linted_change_gives_a_note` (exists) | unchanged | the detail is exactly `not covered: crates/b/src/lib.rs; echo lint` |
| `a_long_lint_line_keeps_the_uncovered_paths` | `two_crates(&[], &[long], "crates/a/**")`, where `long` is `echo ` and 400 times `x` | `Note`, the detail starts with `not covered: crates/b/src/lib.rs; echo x` and has 300 characters |
| `a_diff_close_to_the_cap_gives_a_note` | `gate_record = true`, `diff_cap_lines = 10`; the builder writes `a.txt` with 9 lines; only the build stage runs | one `DiffCap` line, `Note`, detail `9 / 10 lines, close to the cap` |

- [ ] **Step 4: Run** `cargo test -j4 -p factory-checks a_dependents_command` and `cargo test -j4 -p factory-engine --test gate_record`. Expected: the first fails because `gate_paths["lint"]` holds `crates/core/src/a.rs`. In the second, `a_partly_linted_change_gives_a_note` and `a_long_lint_line_keeps_the_uncovered_paths` fail, and `a_diff_close_to_the_cap_gives_a_note` passes already, because it only pins today's behaviour.

- [ ] **Step 5: Implement the coverage rule** in `plan_checks_in`. A template with `{dependents}` adds to `gate_paths` each changed path, matched by the rule or not, whose owning crate is one of the planned dependents after the cap and whose command is valid. It adds no other path. Every other template keeps its rule, and `covered` does not change. The reason: `Workspace::dependents` never returns the crates the rule matched, so a matched path is never linted by its own `{dependents}` command.

- [ ] **Step 6: Implement the line** in `gate_checks_run`: when paths are uncovered, the detail is `not covered: <capped_list>; <commands>`.

- [ ] **Step 7: Run** `cargo test -j4 -p factory-checks` and `cargo test -j4 -p factory-engine`. Expected: all pass, with the 2 new plan tests and the 2 new engine tests among them.

- [ ] **Step 8: Update the docs** in `software-factory.md`: the `note` row reads `not covered: a, b (+N more); <commands>`, and the text above says that a `{dependents}` command covers only the crates it runs on.

Next plan: none
