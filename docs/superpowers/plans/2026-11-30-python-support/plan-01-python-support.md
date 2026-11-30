# Worktree Setup Step Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **Spec:** docs/superpowers/specs/2026-11-30-python-support-design.md

> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** Add a `setup` setting whose commands the driver runs to prepare a job worktree, before the first build and before every checks run.

**Commit:** feat(engine): run setup commands in worktrees

**Architecture:** `factory-core` holds the new `setup` key, `factory-checks` runs the commands with the existing check runner, and a new `factory-engine/src/setup.rs` adds the worktree rules around it. The checks stage reports a setup failure as a failed check; the build stage parks a first build as the new kind `setup-failed`. Like the check runner and the git layer, setup uses `factory_checks` and `factory_git::Repo` directly, with no new port.

**Tech Stack:** Rust, git2, the existing dashboard JavaScript.

## Global Constraints

- Setup commands run like check commands: split on whitespace, no shell, working directory is the job workdir, own process group, 900 s time limit (`DEFAULT_TIMEOUT`), in list order, stop at the first failure.
- `setup` defaults to empty. A project without it behaves exactly as before.
- A passing setup command adds no `PASS` line and no check result.
- No new board field is required, and the board JSON stays compatible with the dashboard. No new gate card.
- The repo override file keeps accepting only `risk_paths` and `checks`.
- cargo commands are per crate with `-j4`, never `--workspace` or `--all`, never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")` and `expect_err`. No `#[allow(...)]`.
- Comments are short full sentences that end with a period.

## Review Focus

1. A setup command that creates only ignored files, such as `.venv`: the user expects it to pass and the files to stay. Pinned by `setup_may_create_ignored_files`.
2. A worktree that already holds uncommitted work when setup fails: the user expects that work to survive. Pinned by `a_failed_setup_never_restores_a_dirty_worktree`.
3. A job with plan tasks whose first task is committed, then retried: the user expects no pre-build setup run. Pinned by `setup_does_not_run_before_the_build_after_the_first_commit`.
4. A rework of a `setup-failed` park on a plan with tasks: the user expects the builder to get the failure output and the note. Pinned by `rework_of_a_setup_park_hands_the_output_to_the_builder`.
5. A diff with no planned check command: the user expects no setup run and the `no-checks` gate as before. Pinned by `a_diff_with_no_planned_command_runs_no_setup`.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-core/src/config.rs`, `settings_block.rs`, `resolve.rs` | the `setup` key and its rules |
| `crates/factory-checks/src/plan.rs`, `run.rs`, `lib.rs` | validation and `run_setup` |
| `crates/factory-git/src/reset.rs`, `stage.rs` | dirty paths and restore |
| `crates/factory-engine/src/setup.rs` (new), `checks_stage.rs` | setup rules, checks-time use |
| `crates/factory-engine/src/build.rs`, `rework.rs`, `gate_record.rs` | pre-build park and rework |
| `crates/factory-core/src/park.rs`, `crates/factory-cli/src/commands.rs` | the `setup-failed` kind and its rework |
| `dashboard/static/board.js`, `projects.js` | label and rework mirrors |
| `docs/reference/*.md`, `docs/guides/factory-user-guide.md` | docs |

### Task 1: The `setup` setting and its runner

**Files:**
- Modify: `crates/factory-core/src/config.rs`, `crates/factory-core/src/settings_block.rs`, `crates/factory-checks/src/plan.rs`, `crates/factory-checks/src/run.rs`, `crates/factory-checks/src/lib.rs`, `crates/factory-engine/src/permissions.rs`, `docs/reference/project-toml-reference.md`, `docs/reference/software-factory.md` (Builder permissions)
- Test: the tests modules of those files and of `crates/factory-core/src/resolve.rs`

**Interfaces:**
- Produces: `Config.setup: Vec<String>` (default empty, one non-empty line per entry).
- Produces: `factory_checks::run_setup(workdir: &Path, commands: &[String], timeout: Duration) -> Option<CheckResult>`, `None` when every command passed or the list is empty, else the failed result of the first failing command.
- Produces: `validate_config` also runs `validate_command` on every setup command.

- [ ] **Step 1: Read** `config.rs` (the `check_hints` field and its validation), `settings_block.rs` (`GROUPS`), `run.rs` (`run_one`) and `permissions.rs` (`derived_programs`).

- [ ] **Step 2: Write the failing tests**

In `config.rs`:

```rust
#[test]
fn setup_defaults_to_empty_and_reads_a_list() {
    assert!(Config::parse("").expect("empty").setup.is_empty());
    let cfg = Config::parse("setup = [\"uv sync --locked\"]\n").expect("parse");
    assert_eq!(cfg.setup, vec!["uv sync --locked".to_string()]);
    assert!(Config::fail_closed().setup.is_empty());
}

#[test]
fn a_blank_or_multiline_setup_line_is_refused() {
    for body in ["setup = [\" \"]", "setup = [\"a\\nb\"]"] {
        let err = Config::parse(body).expect_err(body);
        assert!(err.to_string().contains("setup:"), "{err}");
    }
}
```

In `resolve.rs`: `the_override_file_refuses_setup`, built as `any_other_override_key_fails_closed`, with `setup = ["true"]`; assert the same fail-closed result.

In `plan.rs`:

```rust
#[test]
fn a_bad_setup_command_is_rejected() {
    let c = Config {
        setup: vec!["cargo fetch".to_string()],
        ..Config::default()
    };
    assert!(matches!(validate_config(&c), Err(crate::CheckError::MissingJobs(_))));
}
```

In `run.rs`:

```rust
#[test]
fn run_setup_stops_at_the_first_failure() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cmds: Vec<String> = ["touch first", "false", "touch third"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let failed = run_setup(dir.path(), &cmds, Duration::from_secs(10)).expect("a failure");
    assert_eq!(failed.command, "false");
    assert!(!failed.passed);
    assert!(dir.path().join("first").exists());
    assert!(!dir.path().join("third").exists());
}
```

| Test | Input | Assertion |
|---|---|---|
| `run_setup_passes_with_none` | `["true", "true"]` | `None` |
| `run_setup_of_an_empty_list_is_none` | `[]` | `None` |
| `run_setup_times_out` | `["sleep 5"]`, 1 s | summary starts with `timed out` |

In `permissions.rs`:

```rust
#[test]
fn uv_is_never_derived_and_setup_grants_nothing() {
    let mut cfg = with_commands(&["uv run --locked pytest", "/usr/bin/uvx ruff", "make test"]);
    cfg.check_hints = vec!["UV_X=1 uv run x".into()];
    cfg.setup = vec!["poetry install".into()];
    cfg.builder_allow = vec!["Bash(uv add:*)".into()];
    let tools = builder_allowed_tools(&cfg);
    for bare in ["Bash(uv:*)", "Bash(/usr/bin/uvx:*)", "Bash(poetry:*)"] {
        assert!(!tools.contains(&bare.to_string()), "{bare}: {tools:?}");
    }
    for rule in ["Bash(make:*)", "Bash(uv add:*)"] {
        assert!(tools.contains(&rule.to_string()), "{rule}: {tools:?}");
    }
}
```

- [ ] **Step 3: Run them to see the failure**

Run: `cargo test -j4 -p factory-core setup`, `cargo test -j4 -p factory-checks setup`
Expected: compile errors, `no field 'setup' on type 'Config'` and `cannot find function 'run_setup'`.

- [ ] **Step 4: Implement**

Add the field with a doc comment next to `check_hints`, its default, its entry in the one-line validation list, and `("setup", None)` before `checks` in the "Checks and gates." group of `GROUPS`. `run_setup` loops over `run_one` and returns the first result that did not pass. `derived_programs` skips a program whose lowercased basename is in a new constant `NEVER_DERIVED_PROGRAMS: [&str; 2] = ["uv", "uvx"]` in `permissions.rs`; `builder_allow` is unaffected and `config.setup` is not read there. In the reference doc add the `setup` row to "Checks and gates" (type, default, the run rules from Global Constraints, that a project value replaces the preset's list, that the override file cannot set it). In the "Derived programs" line of the software factory doc, say that `uv` and `uvx` are never derived and that setup commands grant nothing.

- [ ] **Step 5: Run the tests**

Run: `cargo test -j4 -p factory-core`, `cargo test -j4 -p factory-checks`, `cargo test -j4 -p factory-engine permissions`, `cargo test -j4 -p factory-cli --test project_toml_reference`
Expected: all pass, including `every_config_key_is_listed_once` and the new tests.

- [ ] **Step 6: Format and lint** `factory-core`, `factory-checks` and `factory-engine` with `cargo fmt -p <crate> -- --check` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings`.

### Task 2: Setup before every checks run

**Files:**
- Create: `crates/factory-engine/src/setup.rs`, `crates/factory-engine/tests/setup.rs`
- Modify: `crates/factory-engine/src/lib.rs`, `crates/factory-engine/src/checks_stage.rs`, `crates/factory-git/src/stage.rs`, `crates/factory-git/src/reset.rs`, `docs/reference/software-factory.md`

**Interfaces:**
- Consumes: `Config.setup`, `factory_checks::run_setup`, `Repo::worktree_is_clean`.
- Produces: `Repo::dirty_paths(&self, wt: &Worktree) -> Result<Vec<String>>`, the sorted paths with staged, unstaged or untracked, not ignored changes.
- Produces: `Repo::restore_to_head(&self, wt: &Worktree) -> Result<()>`, a hard reset to HEAD that also removes untracked, not ignored files and keeps ignored files.
- Produces: `Engine::run_setup(&self, wt: &Worktree, workdir: &Path) -> Result<Option<CheckResult>, EngineError>` in `setup.rs`. `None` means success or an empty `setup`.

- [ ] **Step 1: Read** `checks_stage.rs` (`run_checks_now`, `gate_checks_run`, `planned_checks`), `stage.rs` (`status_options`) and `tests/common/mod.rs` (`Fixture`, `commit_file`, `scripted`).

- [ ] **Step 2: Write the failing tests** in `tests/setup.rs`. Each builds once with `change_effect` (copy the helper from `build_checks.rs`), then calls `checks_stage`.

```rust
fn cmds(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn a_failed_setup_at_checks_time_starts_a_fix_round() {
    let mut fx = Fixture::new();
    let runner = scripted(vec![change_effect("a.txt", 3)]);
    fx.engine(&runner).build_stage().expect("build");
    fx.config.setup = cmds(&["false"]);
    let out = fx.engine(&runner).checks_stage().expect("checks");
    assert_eq!(out, StageOutcome::Advanced(Stage::Build));
    let md = std::fs::read_to_string(fx.job_dir.join("checks.md")).expect("checks.md");
    assert!(md.contains("FAIL false"), "{md}");
    assert!(!md.contains("PASS "), "the check commands are skipped: {md}");
    let findings = std::fs::read_to_string(fx.job_dir.join("changes-r2.md")).expect("findings");
    assert!(findings.contains("false"), "{findings}");
}

#[test]
fn setup_that_dirties_a_clean_worktree_fails_and_is_restored() {
    let mut fx = Fixture::new();
    let runner = scripted(vec![change_effect("a.txt", 3)]);
    fx.engine(&runner).build_stage().expect("build");
    fx.config.setup = cmds(&["touch stray.txt"]);
    fx.engine(&runner).checks_stage().expect("checks");
    let md = std::fs::read_to_string(fx.job_dir.join("checks.md")).expect("checks.md");
    assert!(md.contains("setup changed the worktree: stray.txt"), "{md}");
    let wt = fx.job().worktree.clone().expect("worktree");
    assert!(!Path::new(&wt).join("stray.txt").exists());
}
```

| Test | Setup and input | Assertion |
|---|---|---|
| `a_passing_setup_adds_a_note_and_no_pass_line` | `setup = ["true"]`, check `true` | `checks.md` has exactly one `PASS ` line and a line `setup passed: true`; the job moves to review |
| `setup_may_create_ignored_files` | commit `.gitignore` holding `cache.bin` in `fx.main` first, `setup = ["touch cache.bin"]` | checks pass and `cache.bin` stays in the worktree |
| `a_failed_setup_never_restores_a_dirty_worktree` | write `wip.txt` into the worktree, `setup = ["false"]`, run `final_checks` | the report fails and `wip.txt` still exists |
| `a_diff_with_no_planned_command_runs_no_setup` | `checks = []`, `setup = ["false"]`, run `final_checks` | the report has no result |
| `a_used_up_setup_failure_parks_as_checks_failed` | `fix_rounds = 0`, `setup = ["false"]` | park kind `checks-failed` |
| `a_setup_failure_records_the_checks_gate` | `gate_record = true`, `setup = ["false"]` | `gates.jsonl` holds `checks` fail with detail `setup failed: false`, and `format` and `lint` skipped with detail `setup failed` |

In `crates/factory-git/tests/reset.rs`: `restore_to_head_removes_new_files_and_keeps_ignored_ones`: modify a tracked file, add an untracked file and an ignored file; after the call the tracked file is back, the untracked file is gone, the ignored file stays and `worktree_is_clean` is true.

- [ ] **Step 3: Run them to see the failure**

Run: `cargo test -j4 -p factory-engine --test setup`, `cargo test -j4 -p factory-git --test reset`
Expected: `cannot find function 'restore_to_head'`; the setup tests fail because setup never runs.

- [ ] **Step 4: Implement**

`Engine::run_setup`: return `None` when `config.setup` is empty. Remember `worktree_is_clean` before; call `factory_checks::run_setup`; when the worktree was clean before and is dirty after, call `restore_to_head` and return a failed result. That result keeps the failing command, or the last setup command when all passed, and its summary is `setup changed the worktree: <paths joined by ", ">`. A dirty worktree before setup is never restored. Log the outcome with `tracing`, commands through `factory_telemetry::redact_command`.

In `run_checks_now`: when `plan.commands` is not empty and `config.setup` is not empty, call it first. On failure the report is `ChecksReport { results: vec![failed] }` and no check command runs. On success push the note `setup passed: <commands joined by "; ">`. Pass a `setup_failed` flag to `gate_checks_run` for the gate details above.

In the software factory doc add a "Setup step" section with the checks-time and clean-worktree rules.

- [ ] **Step 5: Run the tests**

Run: `cargo test -j4 -p factory-git`, `cargo test -j4 -p factory-engine`
Expected: all pass, including the 9 new tests.

- [ ] **Step 6: Format and lint** `factory-git` and `factory-engine`.

### Task 3: Setup before the first build and the `setup-failed` park

**Files:**
- Modify: `crates/factory-core/src/park.rs`, `crates/factory-engine/src/setup.rs`, `crates/factory-engine/src/build.rs`, `crates/factory-engine/src/rework.rs`, `crates/factory-engine/src/gate_record.rs`, `crates/factory-cli/src/commands.rs`, `dashboard/static/board.js`, `dashboard/static/projects.js`, `docs/reference/software-factory.md`, `docs/guides/factory-user-guide.md`
- Test: `crates/factory-engine/tests/setup.rs`, tests modules of `park.rs`, `gate_record.rs`, `rework.rs`, `crates/factory-cli/tests/retry_cmd.rs`, `dashboard/tests/board.test.js`, `dashboard/tests/projects.test.js`

**Interfaces:**
- Consumes: `Engine::run_setup`.
- Produces: `ParkKind::SetupFailed`, name `setup-failed`, `resume()` is `Some(ResumeAt::Build)`, `keeps_rework()` is true, `next` is `[factory retry <id>, factory rework <id> <note>, factory cancel <id>]`, gate `checks` fail.
- Produces: `Engine::pre_build_setup(&self, cwd: &Path, base: &str, branch: &str) -> Result<Option<StageOutcome>, EngineError>` and `SETUP_FAILURE_FILE = "setup-failure.md"` in `setup.rs`.

- [ ] **Step 1: Read** `build.rs` (`build_stage`, `build_task`, `start_worktree`), `park.rs` in core (`ParkKind`, `next`, `keeps_rework`, `from_name_reads_every_as_str_name`), `rework.rs` (`open_findings`), the `rework` function in `commands.rs`, and `KEEPS_REWORK` in the dashboard.

- [ ] **Step 2: Write the failing tests**

In `tests/setup.rs`:

```rust
#[test]
fn a_failed_setup_parks_the_first_build_before_any_agent_runs() {
    let mut fx = Fixture::new();
    fx.config.setup = cmds(&["false"]);
    let runner = scripted(vec![]);
    let out = fx.engine(&runner).build_stage().expect("build");
    assert!(matches!(out, StageOutcome::NeedsHuman(ref r) if r.contains("setup failed: false")), "{out:?}");
    assert_eq!(runner.call_count(), 0);
    assert_eq!(fx.job().park_kind.as_deref(), Some("setup-failed"));
    let rec = factory_core::ParkRecord::read(&fx.job_dir).expect("park.json");
    assert_eq!(
        rec.next,
        vec!["factory retry 001", "factory rework 001 <note>", "factory cancel 001"]
    );
    let saved = std::fs::read_to_string(fx.job_dir.join("setup-failure.md")).expect("saved");
    assert!(saved.contains("false"), "{saved}");
}
```

| Test | Setup and input | Assertion |
|---|---|---|
| `a_retry_runs_setup_again_before_the_build` | park as above, `resume_to_build`, `setup = ["true"]`, one `change_effect` | the job reaches review, one builder call |
| `a_rework_skips_the_pre_build_setup` | `setup = ["false"]`, write `rework-note.md` into the job folder, one `change_effect` | the builder runs |
| `a_next_round_rework_skips_the_pre_build_setup` | `setup = ["false"]`, job `round = 2` with `changes-r2.md` | the builder runs |
| `setup_does_not_run_before_the_build_after_the_first_commit` | a plan with two tasks, run the first with `setup = []`, then set `setup = ["false"]` and run the next build step | the second task's builder runs |
| `setup_runs_before_a_task_build` | a plan with two tasks, `setup = ["false"]` | park `setup-failed`, no builder call |

In core `park.rs`: `setup_failed_has_a_stable_name_and_offers_retry_and_rework` (name, resume, `keeps_rework`, `next`), and add `SetupFailed` to the `all` list of `from_name_reads_every_as_str_name`. In engine `gate_record.rs`: add the row `(ParkKind::SetupFailed, None, Some((GateKey::Checks, Fail)))` to the existing table.

In `rework.rs`: `rework_findings_carry_the_setup_failure`, built as `rework_findings_carry_the_failing_check_output` with `park_kind = "setup-failed"` and a `setup-failure.md`.

In `retry_cmd.rs`: `rework_of_a_setup_park_hands_the_output_to_the_builder`, built as `plain_rework_is_allowed_on_machine_and_stopped_parks` for a job with a task plan, `park_kind = "setup-failed"` and a `setup-failure.md` holding `uv sync boom`. Assert that plain rework succeeds, `rework-note.md` holds both the note and `uv sync boom`, and `user-note-r1.md` holds only the note.

Dashboard: in `board.test.js`, `a setup-failed park shows its label and offers retry and rework` (`parkKindLabel("setup-failed")` is `Setup failed`; the card has `factory retry 001` and `factory rework 001` and no `factory approve`). In `projects.test.js`, `jobActions` for `{ stage: "needs-human", park_resume: "build", park_kind: "setup-failed" }` is `["retry", "rework", "cancel"]`.

- [ ] **Step 3: Run them to see the failure**

Run: `cargo test -j4 -p factory-core setup_failed`, `node --test` in `dashboard`
Expected: `no variant named 'SetupFailed'`; the two dashboard label assertions fail.

- [ ] **Step 4: Implement**

`pre_build_setup` returns `None` without running anything when `config.setup` is empty, the job's `round` is above 1, `rework-note.md` exists, or `repo.commits_above(base, tip)` of the branch is not empty. Otherwise it calls `run_setup` on `repo.workdir_in(cwd)`. On failure it writes `SETUP_FAILURE_FILE` (a first line `The setup command failed. Fix it.`, then `## <command> (<summary>)` and the output tail) and parks with `ParkKind::SetupFailed`, reason `setup failed: <command>: <summary>`, one part titled `Setup output`. Call it in `build_stage` and in `build_task` right after the worktree is known and before any builder spec runs; return its outcome when it is `Some`.

`open_findings` returns the file's text for `setup-failed`. In the CLI `rework`, the mid-task arm writes `d.rework_findings(id, note)?` into `rework-note.md` when the park kind is `setup-failed`, and the plain note otherwise.

Dashboard: add the label, add the kind to `PARK_RED` and to both keeps-rework lists.

Docs: extend the "Setup step" section with the pre-build rule and rework; add `setup-failed` to the park tables of the software factory doc and the user guide.

- [ ] **Step 5: Run the tests**

Run: `cargo test -j4 -p factory-core`, `cargo test -j4 -p factory-engine`, `cargo test -j4 -p factory-cli --test retry_cmd`, `cargo test -j4 --manifest-path dashboard/Cargo.toml`, `node --test` in `dashboard`
Expected: all pass.

- [ ] **Step 6: Format and lint** `factory-core`, `factory-engine`, `factory-cli`, and the dashboard with `--manifest-path dashboard/Cargo.toml`.

Next plan: docs/superpowers/plans/2026-11-30-python-support/plan-02-python-support.md
