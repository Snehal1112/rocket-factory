# Name the real trigger of a risky park Implementation Plan

> **Spec:** docs/superpowers/specs/2026-12-30-risk-park-message-design.md

> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A risky park lists only the files that keep the diff risky, and says whether the Cargo files were cleared.

**Commit:** feat(risk): name the real trigger of a risky park

**Architecture:** `Engine::risk_in` runs the Cargo lock check whenever at least one risky path is `cargo_clearable`, and drops the cleared files from the list. `review.rs` adds the check's note to the park reason and the gate line.

**Tech Stack:** Rust, the `factory-engine` crate.

## Global Constraints

- No unwrap in production Rust. Tests use `.expect("...")`.
- A mixed diff stays `DiffClass::Risky`. No path that is not `cargo_clearable` is ever removed from the list.
- The park reason and the gate line show at most 5 names per crate list, then ` (+N more)`. The ledger, `cargo-check.txt` and the park card keep every name, so `outside_note` does not change.
- No new port: the logic stays inside `Engine::risk_in` and `review.rs`, with no new call to git, an agent or a check.

## Review Focus

1. Mixed diff and the check cannot run: every path stays listed. `a_mixed_diff_keeps_all_paths_when_the_check_cannot_run`.
2. Mixed diff with a stored pass: the list is still shortened. `a_stored_pass_still_lists_the_other_paths`.
3. A Cargo file that another glob also names: it stays listed after a pass. `a_cargo_file_another_glob_names_stays_listed`.
4. Diff with no Cargo file: no cargo run and no note. `a_diff_with_no_cargo_file_has_no_note`.
5. A crate list of exactly 5 names: no `more` suffix. `the_short_note_caps_long_lists`.

## File Structure

- `crates/factory-engine/src/cargo_risk.rs`: the verdict for mixed diffs.
- `crates/factory-engine/src/review.rs`: `short_note`, `risk_reason`, `risky_before_clearing` and `risk_line`.
- `docs/reference/software-factory.md`: the Cargo lock check section.

---

### Task 1: Run the lock check on mixed diffs

**Files:**
- Modify: `crates/factory-engine/src/cargo_risk.rs` (`risk_in`, tests)

**Interfaces:**
- Consumes: `cargo_clearable(path, config) -> bool`, `Risk { class, risky, note }`.
- Produces: `Engine::risk_in` keeps its signature. For a mixed diff with a passing check it returns `Risky` with `risky` holding only the paths that are not `cargo_clearable`, and `note` equal to `PASS_NOTE`.

- [ ] **Step 1: Read** `risk_in` and the test module of `cargo_risk.rs` (`engine_with_job`, `workspace`, `config`, `passing_job`, `outside_job`, `risk_of`).

- [ ] **Step 2: Write the failing tests** in the test module.

```rust
/// Adds a risky file that is not a Cargo file to a job's head files.
fn mixed(head: Vec<(&'static str, String)>) -> JobRepo {
    let mut head = head;
    head.push(("a/src/guard.rs", "\n".to_string()));
    engine_with_job(&workspace(""), &head)
}

fn mixed_config() -> Config {
    let mut cfg = config();
    cfg.risk_paths.push("a/src/guard.rs".into());
    cfg
}

/// The head files of `passing_job`.
fn passing_head() -> Vec<(&'static str, String)> {
    workspace("b = { path = \"../b\" }\n")
        .into_iter()
        .filter(|(n, _)| *n == "a/Cargo.toml" || *n == "Cargo.lock")
        .collect()
}

#[test]
fn a_mixed_diff_drops_cleared_cargo_files() {
    let job = mixed(passing_head());
    let engine = job.engine(mixed_config());
    let paths = engine.job_changed_paths().expect("paths");
    let root = tempfile::tempdir().expect("temp root");
    let risk = engine.risk_in(&paths, root.path());
    assert_eq!(risk.class, DiffClass::Risky);
    assert_eq!(risk.risky, vec!["a/src/guard.rs"]);
    assert_eq!(risk.note.as_deref(), Some(PASS_NOTE));
}
```

The other tests share that shape. `passing_job`, `outside_job` and `passing_head` give the inputs.

| Test | Inputs | Assertions |
|---|---|---|
| `a_mixed_diff_keeps_uncleared_cargo_files` | `mixed` with the `Cargo.lock` of `outside_job` | `risky == ["Cargo.lock", "a/src/guard.rs"]`, note contains `outside crates added: libc 0.2.1` |
| `a_mixed_diff_with_the_check_off_has_no_note` | `mixed(passing_head())`, `cargo_lock_check = false` | `risky == ["Cargo.lock", "a/Cargo.toml", "a/src/guard.rs"]`, `note.is_none()` |
| `a_mixed_diff_keeps_all_paths_when_the_check_cannot_run` | `mixed(passing_head())`, temp root inside a folder that holds a `Cargo.toml`, as `a_cargo_file_above_the_export_folder_is_unknown` does | all three paths listed, note contains `a Cargo file sits above the export folder` |
| `a_stored_pass_still_lists_the_other_paths` | `mixed(passing_head())`, `write_store(&job.job_dir, &store_key(&job.head, &mixed_config()), true, PASS_NOTE)` first | `risky == ["a/src/guard.rs"]` |
| `a_cargo_file_another_glob_names_stays_listed` | `mixed(passing_head())`, extra glob `a/*` in the config | `risky == ["a/Cargo.toml", "a/src/guard.rs"]` |
| `a_diff_with_no_cargo_file_has_no_note` | `mixed(Vec::new())` | `risky == ["a/src/guard.rs"]`, `note.is_none()`, the temp root stays empty (`is_empty`) |

- [ ] **Step 3: Run** `cargo test -j4 -p factory-engine cargo_risk`. Expected: the new tests for mixed diffs fail, the first with a `risky` list that still holds `Cargo.lock` and `a/Cargo.toml`.

- [ ] **Step 4: Implement.** In `risk_in`, return early with no note only when `cargo_lock_check` is off or no risky path is `cargo_clearable`. Build the result from the stored or fresh `same` flag: on `same`, remove the `cargo_clearable` paths from the list, and the class is `Normal` only when nothing is left.

- [ ] **Step 5: Run** `cargo test -j4 -p factory-engine cargo_risk`. Expected: all tests pass, 0 failed.

### Task 2: Put the note in the park reason

**Files:**
- Modify: `crates/factory-engine/src/review.rs` (`risk_line`, the `DecideInput` built after it, tests)
- Modify: `docs/reference/software-factory.md`

**Interfaces:**
- Consumes: `Risk { risky, note }` from Task 1, `risk_summary(paths, cfg) -> String`, `classify_paths`.
- Produces: `fn short_note(note: &str) -> String`; `fn risk_reason(risky: &[String], note: Option<&str>, cfg: &Config) -> String`, used for `DecideInput::risky_summary`; `fn risky_before_clearing(paths: &[String], cfg: &Config) -> Vec<String>`, the paths that match `risk_paths`, written to `risky-paths.txt`.

- [ ] **Step 1: Read** `risk_line`, the code around its call in `review.rs`, the test module of `review.rs`, and the Cargo lock check section of `docs/reference/software-factory.md`.

- [ ] **Step 2: Write the failing tests.** Import what the test module needs.

```rust
#[test]
fn a_risky_line_carries_the_note() {
    let (result, text) = risk_line(true, &["a.rs".to_string()], Some("n"));
    assert_eq!(result, GateResult::Note);
    assert_eq!(text, "risky: a.rs; n");
}

#[test]
fn the_reason_carries_the_note() {
    let cfg = Config {
        risk_paths: vec!["a.rs".into()],
        ..Config::default()
    };
    let paths = ["a.rs".to_string()];
    assert_eq!(risk_reason(&paths, Some("n"), &cfg), "risky paths (1): a.rs; n");
    assert_eq!(risk_reason(&paths, None, &cfg), "risky paths (1): a.rs");
}

#[test]
fn the_short_note_caps_long_lists() {
    let head = "cargo lock check: outside crates added: ";
    let tail = "; removed: none; source or checksum changed: none, diff stays risky";
    let seven = format!("{head}c1 1, c2 1, c3 1, c4 1, c5 1, c6 1, c7 1{tail}");
    assert_eq!(
        short_note(&seven),
        format!("{head}c1 1, c2 1, c3 1, c4 1, c5 1 (+2 more){tail}")
    );
    let five = format!("{head}c1 1, c2 1, c3 1, c4 1, c5 1{tail}");
    assert_eq!(short_note(&five), five);
    let other = "cargo lock check: a, b, c, d, e, f, g, diff stays risky";
    assert_eq!(short_note(other), other);
}

#[test]
fn risky_before_clearing_keeps_cargo_files() {
    let cfg = Config {
        risk_paths: vec!["**/Cargo.lock".into(), "g.rs".into()],
        ..Config::default()
    };
    let paths = ["Cargo.lock", "g.rs", "n.rs"].map(String::from);
    assert_eq!(risky_before_clearing(&paths, &cfg), vec!["Cargo.lock", "g.rs"]);
}
```

- [ ] **Step 3: Run** `cargo test -j4 -p factory-engine review`. Expected: `cannot find function 'risk_reason' in this scope`.

- [ ] **Step 4: Implement** the three functions. `short_note` acts only on a note that starts with `cargo lock check: outside crates added: `; the suffix `, diff stays risky` is kept as it is. `risk_reason` is the summary, then `; <short note>` when there is a note; use it for `risky_summary`. Write `risky_before_clearing` of the changed paths to `risky-paths.txt` where `risk.risky` is written now. Rename the third argument of `risk_line` to `note` and append `; <short note>` to a risky line. The pass cases stay as they are. In the existing test `risk_line_cleared_by_lock_says_so`, change the expected risky text to `risky: a.rs; x`, and update the doc comment that says the note is ignored for a risky diff.

- [ ] **Step 5: Run** `cargo test -j4 -p factory-engine review`, then `cargo clippy -j4 -p factory-engine --all-targets -- -D warnings` and `cargo fmt -p factory-engine`. Expected: 0 failed, no warnings.

- [ ] **Step 6: Update the doc.** In the Cargo lock check section: the check also runs when a diff has other risky paths; a pass then removes the Cargo files from the list while the diff stays risky; the note is part of the park reason and the `risk` gate line; the park reason and the `risk` line cut crate lists to 5 names while the ledger and the card keep every name. Replace the sentence that says a risky non-Cargo path keeps the diff risky without running cargo.

Next plan: none
