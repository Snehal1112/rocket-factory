# Gate truth fixes

## Goal

The no-tests gate reads what git really changed, and a `format` or `lint` line always shows what it
left out, so the owner can trust a gate line without opening the diff. Fixes #164, #165 and #166.

## Overview

Job 129 made the gate lines say what they checked. A review of the merged code (`6a5d9e0`) by two
independent readers found seven problems. Most share one cause: the gate reads the written diff file
with its own parser, and the tests of that parser use hand-written text that git never prints.

A false "no test" costs more than a wrong line. The same answer tells the reviewer to "treat missing
tests as a blocker" (`crates/factory-engine/src/specs.rs:722`), even with `require_tests = false`.

| # | Problem | Result today |
|---|---|---|
| 1 | One file that is not UTF-8 makes the whole diff unreadable | False "no test" |
| 2 | Paths start at the repository root, the settings at the project folder (#165) | False "no test" in a subfolder project |
| 3 | `not covered: ...` follows the command list and is cut at 300 characters | The reason is missing |
| 4 | `test.describe(`, `Deno.test(` and `QUnit.test(` stopped counting | False "no test" |
| 5 | A moved file is printed as a delete and a full add | False "test added" |
| 6 | `diff.mnemonicPrefix` in the user's git config changes the `b/` prefix | Wrong path matches |
| 7 | A `{dependents}` lint command marks the changed crate as linted | False `pass` |

## Current state

| Piece | Where | Today |
|---|---|---|
| Diff text | `crates/factory-git/src/diff.rs:55` `diff_to_files` | Writes the reviewer's diff file. No rename detection. |
| Reading it | `crates/factory-engine/src/checks_stage.rs:507`, `crates/factory-engine/src/review.rs:97` | `read_to_string(..).ok()`, so a bad byte gives `None`, which counts as no test |
| Parser | `crates/factory-core/src/gate.rs` `added_test_files`, `hunk_sizes`, `header_path`, `unquote` | Finds files and added lines in the text |
| Rules | same file, `is_test_line`, `holds_marker`, the two `DEFAULT_` lists | Test path with an added line, or a marker in a code file |
| Gate line | `checks_stage.rs:226` | `<commands>; not covered: a, b`, cut by `MAX_DETAIL = 300` in `gate_record.rs` |
| Gate coverage | `crates/factory-checks/src/plan.rs:168-184` | Fills `covered` (for `no-checks`) and `gate_paths` with the same rule |

## Non-goals

- Any change to the reviewer's diff file, the diff stat, the diff cap or the risk rules. A move still
  lists both paths there.
- Any change to what `no-checks` parks. Its `covered` set keeps its rule, including for `{dependents}`.
- Finding a test that moved from one file into another file that already existed.
- Finding markers inside comments. They still count.
- New settings.

It is a failure if a job parks because of this change, with one exception the owner chose: a job that
changes code and only moves tests. It now gets the "no test" note, so the reviewer may block it, and
with `require_tests = true` it parks.

## Approaches

| Considered | Trade-off | Chosen |
|---|---|---|
| A. Take the added lines from git as data and delete the parser | Fixes 1, 5, 6 and #166 at the root. Touches the git crate. | **Yes** |
| B. Keep the parser and patch each bug | Smaller per fix, but the parser must keep up with every form git prints | No |

## Design

```
git trees -> added_lines (renames found) -> project paths -> added_test_files -> gate line, reviewer note
```

### 1. Added lines from git

A new file-free function next to `diff_counts` in `crates/factory-git/src/diff.rs`:

```rust
/// The added lines of one file.
pub struct AddedLines { pub path: String, pub lines: Vec<String> }

impl Repo {
    /// The added lines between two commits, per file, in diff order. A moved file gives only its new lines.
    pub fn added_lines(&self, base: &str, head: &str) -> Result<Vec<AddedLines>>;
}
```

- It runs git2's rename detection with git2's default similarity (50%) on its own diff object, so
  `tree_diff`, `changed_paths` and `diff_to_files` do not change.
- `path` is the new path relative to the repository root, read from the delta and never from text.
- A path or a line that is not UTF-8 is converted with `from_utf8_lossy`. A line has no line ending.
- Binary files, deleted files, pure moves and mode changes have no added lines and are left out.

### 2. The no-tests rule

`added_test_files` in `factory-core` takes data instead of text. `factory-core` has no git dependency,
so the engine passes plain pairs:

```rust
pub fn added_test_files(added: &[(String, Vec<String>)], config: &Config) -> Vec<String>;
```

- The engine gets one helper that both the checks stage and the review stage use. It calls
  `added_lines`, turns each path into a project path with `Repo::scoped_paths`, then calls the rule.
  The gate line names the project path.
- `hunk_sizes`, `header_path` and `unquote` are deleted with their tests.
- A git error is returned like the other git errors of both stages. There is no "unreadable diff" case
  any more.
- A test path that is a doc path counts only when `code_paths` is set and matches it. So
  `.claude/tests/h.py` counts with `code_paths = [".claude/**"]`, and `tests/README.md` still does not
  count by default.

Additions to the built-in lists:

| List | Added |
|---|---|
| Test markers | `test.describe(`, `Deno.test(`, `QUnit.test(` |
| Test paths | `**/*.test.js`, `**/*.test.jsx`, `**/*.test.mjs`, `**/*.spec.js`, `**/*.spec.jsx`, `**/*.spec.mjs`, `**/*.spec.tsx`, `**/*_test.ts`, `**/tests.rs` |

The rule that a marker must not follow a dot stays, so `regex.test(` does not count.

### 3. The `format` and `lint` line

The reason comes first, so the 300-character cut only removes commands:

`not covered: crates/b/src/lib.rs; cargo clippy -j4 -p a --all-targets -- -D warnings`

The list keeps its cap of five names and `(+N more)`. `pass`, `fail` and `skipped` lines do not change.

### 4. Coverage with `{dependents}`

`gate_paths` gets a path from a template that holds `{dependents}` but not `{crate}` only when the
path's own crate is one of the planned dependents, after the cap. A template with `{crate}`, or with
neither, keeps today's rule. `covered` does not change.

### 5. Test for the diff cap note (#164)

An engine test runs a real build whose diff is between 80% and 100% of a small `diff_cap_lines`, and
reads the `diff-cap` line.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| Latin-1 file next to a new test | The test is found |
| Pure move of `tests/a.rs` to `tests/b.rs`, with a code change | `note`, no test added |
| The same move with one new line | `pass`, names `tests/b.rs` |
| Move of a source file that holds `#[test]` | No test added |
| File name with an accent, a space, a quote or a control character | The real name is matched and shown |
| Empty diff, or docs only | `pass`, `no code changed` |
| Five crates with long clippy commands and one uncovered path | The line starts with `not covered:` and names the path |

## Testing

Commands: `cargo test -j4 -p factory-git`, `-p factory-core`, `-p factory-checks` and
`cargo test -j4 -p factory-engine --test gate_record`.

- **factory-git**, on real repositories in temp folders: `added_lines_lists_new_lines_per_file`,
  `a_pure_move_has_no_added_lines`, `a_moved_and_edited_file_gives_only_its_new_lines`,
  `a_latin1_file_does_not_hide_the_others`, `binary_and_deleted_files_are_left_out`,
  `odd_file_names_are_returned_as_they_are`, `mnemonic_prefixes_do_not_change_the_paths` (the setting is
  written to the repository's own config), `changed_paths_still_lists_both_sides_of_a_move`.
- **factory-core**: the existing marker and path tests move to the new input.
  New: `a_dotted_test_call_from_the_list_counts`, `a_regex_test_call_does_not_count`,
  `the_default_test_paths_cover_javascript_and_tests_rs`,
  `a_doc_folder_listed_as_code_can_hold_tests`.
- **factory-checks**: `a_dependents_command_does_not_cover_the_changed_crate`,
  `a_changed_crate_that_is_also_a_dependent_is_covered`, and a check that `no-checks` coverage is the
  same as before for both.
- **factory-engine**, through the real stages: `a_latin1_file_does_not_hide_a_test`,
  `a_moved_test_is_not_an_added_test`, `a_subfolder_project_matches_its_own_test_paths`,
  `the_reviewer_is_told_the_same_as_the_gate`, `a_long_lint_line_keeps_the_uncovered_paths`,
  `a_diff_close_to_the_cap_gives_a_note`. The existing
  `a_partly_linted_change_gives_a_note` gets the new order.

## Files changed

`crates/factory-git/src/diff.rs` and `lib.rs`, a new test file in `crates/factory-git/tests/`,
`crates/factory-core/src/gate.rs` and the tests in `preset.rs`, `crates/factory-checks/src/plan.rs`,
`crates/factory-engine/src/checks_stage.rs` and `review.rs`, `crates/factory-engine/tests/gate_record.rs`,
`docs/reference/software-factory.md`, `docs/reference/project-toml-reference.md`.

## Constraints

- The diff touches safety files listed in `.factory/override.toml`, so the job waits for the owner.
- Git is read through git2 only. No new dependency.
- The gate record format does not change, and old lines keep their text.
- It is one job with one plan. It starts after jobs 130 and 131, which edit the same reference doc.

## Acceptance criteria

- A diff with a Latin-1 file and a new test file gives a `no-tests` pass that names the test file.
- A job that changes code and only moves a test file gives a `no-tests` note, and the reviewer gets the missing-test line.
- A moved test file with one new line gives a pass that names its new path.
- In a project in a subfolder, `test_paths = ["spec/**"]` matches a new file in that project's `spec` folder.
- `Deno.test(`, `test.describe(` and `QUnit.test(` count as tests, and `regex.test(` does not.
- `diff.mnemonicPrefix = true` does not change which tests are found.
- A `lint` note with a command list over 300 characters still names the uncovered path.
- A lint command that runs only on dependents gives a `lint` note that names the changed crate's path, and the job does not park.
- A real build with a diff from 80% of the cap writes a `diff-cap` note.
- The diff text parser is gone, and both reference docs match the new rules.

## Out of scope

- The other open gate tickets, #142 and #144.

## Decisions

- Is one small job for all seven problems, with #164 and #166, the right scope? Options: yes, a smaller set. Chosen: yes. Decided by: user
- What does the gate say when a job only moves a test file? Options: A a move does not count, B it counts and the docs change, C its own note. Chosen: A. Decided by: user
- How does the gate read added lines? Options: from git as data, or a patched text parser. Chosen: from git as data. Decided by: user
- How do dotted test calls count again? Options: add the known ones to the list, drop the dot rule. Chosen: add them, so `regex.test(` stays out. Decided by: user
- Which extra test file names count by default? Chosen: the JavaScript forms, `_test.ts` and `tests.rs`, because this repository and Rocket use them. Decided by: user
- Does a `{dependents}` command still count as coverage for `no-checks`? Chosen: yes, so no job starts to park. Decided by: user
