mod common;

use std::path::PathBuf;
use std::time::Duration;

use common::{commit_file, scripted, Effect, Fixture, ScriptedRunner};
use factory_core::gate_record::{read, GateKey, GateResult};
use factory_core::{ParkKind, ParkRecord, Stage};
use factory_engine::StageOutcome;

/// A builder that writes a file and leaves it uncommitted, as the real builder now does.
fn change_effect(file: &'static str, lines: usize) -> Effect {
    Box::new(move |spec| {
        let body: String = (0..lines).map(|n| format!("line {n}\n")).collect();
        std::fs::write(spec.cwd.join(file), body).expect("write change");
        "done".to_string()
    })
}

fn cmds(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// A fixture with one build done, and the runner for the later stages.
fn built(mut fx: Fixture, setup: &[&str]) -> (Fixture, ScriptedRunner) {
    let runner = scripted(vec![change_effect("a.txt", 3)]);
    fx.engine(&runner).build_stage().expect("build");
    fx.config.setup = cmds(setup);
    (fx, runner)
}

fn checks_md(fx: &Fixture) -> String {
    std::fs::read_to_string(fx.job_dir.join("checks.md")).expect("checks.md")
}

fn worktree(fx: &Fixture) -> PathBuf {
    PathBuf::from(fx.job().worktree.expect("worktree"))
}

#[test]
fn a_failed_setup_at_checks_time_starts_a_fix_round() {
    let (fx, runner) = built(Fixture::new(), &["false"]);
    let out = fx.engine(&runner).checks_stage().expect("checks");
    assert_eq!(out, StageOutcome::Advanced(Stage::Build));
    let md = checks_md(&fx);
    assert!(md.contains("FAIL false"), "{md}");
    assert!(
        !md.contains("PASS "),
        "the check commands are skipped: {md}"
    );
    let findings = std::fs::read_to_string(fx.job_dir.join("changes-r2.md")).expect("findings");
    assert!(findings.contains("false"), "{findings}");
}

#[test]
fn setup_that_dirties_a_clean_worktree_fails_and_is_restored() {
    let (fx, runner) = built(Fixture::new(), &["touch stray.txt"]);
    fx.engine(&runner).checks_stage().expect("checks");
    let md = checks_md(&fx);
    assert!(md.contains("setup changed the worktree: stray.txt"), "{md}");
    assert!(md.contains("FAIL touch stray.txt"), "{md}");
    assert!(!worktree(&fx).join("stray.txt").exists());
}

#[test]
fn setup_that_fails_and_dirties_keeps_the_command_and_output_and_is_restored() {
    let fx = Fixture::new();
    commit_file(&fx.main, "setup.sh", "echo boom\ntouch stray.txt\nexit 3\n");
    let (fx, runner) = built(fx, &["sh setup.sh"]);
    let report = fx.engine(&runner).final_checks().expect("checks");
    assert_eq!(report.results.len(), 1, "{report:?}");
    let failed = &report.results[0];
    assert_eq!(failed.command, "sh setup.sh");
    assert_eq!(failed.tail, "boom");
    assert_eq!(failed.summary, "setup changed the worktree: stray.txt");
    assert!(!worktree(&fx).join("stray.txt").exists());
}

#[test]
fn a_dirty_setup_names_five_paths_and_a_count() {
    let (fx, runner) = built(Fixture::new(), &["touch s1 s2 s3 s4 s5 s6 s7"]);
    let report = fx.engine(&runner).final_checks().expect("checks");
    assert_eq!(
        report.results[0].summary,
        "setup changed the worktree: s1, s2, s3, s4, s5 (+2 more)"
    );
}

#[test]
fn a_dirty_setup_replaces_control_characters_in_paths() {
    let (fx, runner) = built(Fixture::new(), &["touch bad\u{1}name"]);
    let report = fx.engine(&runner).final_checks().expect("checks");
    assert_eq!(
        report.results[0].summary,
        "setup changed the worktree: bad?name"
    );
}

#[test]
fn a_passing_setup_adds_a_note_and_no_pass_line() {
    let (fx, runner) = built(Fixture::new(), &["true"]);
    let out = fx.engine(&runner).checks_stage().expect("checks");
    assert_eq!(out, StageOutcome::Advanced(Stage::Review));
    let md = checks_md(&fx);
    assert_eq!(
        md.lines().filter(|l| l.starts_with("PASS ")).count(),
        1,
        "{md}"
    );
    assert!(md.lines().any(|l| l == "setup passed: true"), "{md}");
}

#[test]
fn setup_may_create_ignored_files() {
    let fx = Fixture::new();
    commit_file(&fx.main, ".gitignore", "cache.bin\n");
    let (fx, runner) = built(fx, &["touch cache.bin"]);
    let out = fx.engine(&runner).checks_stage().expect("checks");
    assert_eq!(out, StageOutcome::Advanced(Stage::Review));
    assert!(worktree(&fx).join("cache.bin").exists());
}

#[test]
fn a_failed_setup_never_restores_a_dirty_worktree() {
    let (fx, runner) = built(Fixture::new(), &["false"]);
    let wip = worktree(&fx).join("wip.txt");
    std::fs::write(&wip, "wip\n").expect("wip");
    let report = fx.engine(&runner).final_checks().expect("checks");
    assert!(!report.all_passed());
    assert!(wip.exists());
}

#[test]
fn a_diff_with_no_planned_command_runs_no_setup() {
    let (mut fx, runner) = built(Fixture::new(), &["false"]);
    fx.config.checks = Vec::new();
    let report = fx.engine(&runner).final_checks().expect("checks");
    assert!(report.results.is_empty(), "{report:?}");
}

#[test]
fn a_used_up_setup_failure_parks_as_checks_failed() {
    let mut fx = Fixture::new();
    fx.config.fix_rounds = 0;
    let (fx, runner) = built(fx, &["false"]);
    let out = fx.engine(&runner).checks_stage().expect("checks");
    assert!(matches!(out, StageOutcome::NeedsHuman(_)), "{out:?}");
    let rec = ParkRecord::read(&fx.job_dir).expect("park.json");
    assert_eq!(rec.kind, ParkKind::ChecksFailed);
}

/// A fresh job whose first build parks on a failing setup.
fn parked_on_setup() -> Fixture {
    let mut fx = Fixture::new();
    fx.config.setup = cmds(&["false"]);
    fx.engine(&scripted(vec![])).build_stage().expect("build");
    assert_eq!(fx.job().park_kind.as_deref(), Some("setup-failed"));
    fx
}

/// A job in Build with a plan of two tasks.
fn two_tasks() -> Fixture {
    let fx = Fixture::new();
    let plan = "# P\n\n### Task 1: first\n\nx\n\n### Task 2: second\n\ny\n";
    std::fs::write(&fx.plan_file, plan).expect("plan");
    factory_engine::BoardStore::new(&fx.board_path, Duration::from_secs(5))
        .update_job("001", |j| j.set_stage(Stage::Build, None, false, 1.0))
        .expect("stage");
    fx
}

#[test]
fn a_failed_setup_parks_the_first_build_before_any_agent_runs() {
    let mut fx = Fixture::new();
    fx.config.setup = cmds(&["false"]);
    let runner = scripted(vec![]);
    let out = fx.engine(&runner).build_stage().expect("build");
    assert!(
        matches!(out, StageOutcome::NeedsHuman(ref r) if r.contains("setup failed: false")),
        "{out:?}"
    );
    assert_eq!(runner.call_count(), 0);
    assert_eq!(fx.job().park_kind.as_deref(), Some("setup-failed"));
    let rec = ParkRecord::read(&fx.job_dir).expect("park.json");
    assert_eq!(
        rec.next,
        vec![
            "factory retry 001",
            "factory rework 001 <note>",
            "factory cancel 001"
        ]
    );
    let saved = std::fs::read_to_string(fx.job_dir.join("setup-failure.md")).expect("saved");
    assert!(saved.contains("false"), "{saved}");
}

#[test]
fn a_pre_build_setup_failure_records_the_checks_gate() {
    let mut fx = Fixture::new();
    fx.config.gate_record = true;
    fx.config.setup = cmds(&["false"]);
    fx.engine(&scripted(vec![])).build_stage().expect("build");
    assert_setup_gates(&fx, "setup failed: false: exit 1");
}

#[test]
fn a_pre_build_setup_failure_stores_no_secret() {
    let mut fx = Fixture::new();
    fx.config.gate_record = true;
    fx.config.setup = cmds(&["false --token hunter2"]);
    let out = fx.engine(&scripted(vec![])).build_stage().expect("build");
    assert!(
        matches!(out, StageOutcome::NeedsHuman(ref r) if r.contains("--token [redacted]")),
        "{out:?}"
    );
    let mut files = vec![fx.board_path.clone()];
    for entry in std::fs::read_dir(&fx.job_dir).expect("job dir") {
        files.push(entry.expect("entry").path());
    }
    for name in ["park.json", "setup-failure.md"] {
        assert!(files.contains(&fx.job_dir.join(name)), "{files:?}");
    }
    for file in files {
        let text = std::fs::read_to_string(&file).expect("read");
        assert!(!text.contains("hunter2"), "{}: {text}", file.display());
    }
}

#[test]
fn a_retry_runs_setup_again_before_the_build() {
    let mut fx = parked_on_setup();
    fx.resume_to_build();
    let runner = scripted(vec![]);
    fx.engine(&runner).build_stage().expect("build");
    assert_eq!(runner.call_count(), 0, "setup still fails");

    fx.resume_to_build();
    fx.config.setup = cmds(&["true"]);
    let runner = scripted(vec![change_effect("a.txt", 3)]);
    let out = fx.engine(&runner).build_stage().expect("build");
    assert_eq!(out, StageOutcome::Advanced(Stage::Review));
    assert_eq!(runner.call_count(), 1);
}

#[test]
fn a_rework_skips_the_pre_build_setup() {
    let mut fx = Fixture::new();
    fx.config.setup = cmds(&["false"]);
    std::fs::write(fx.job_dir.join("rework-note.md"), "fix the setup").expect("note");
    let runner = scripted(vec![change_effect("a.txt", 3)]);
    fx.engine(&runner).build_stage().expect("build");
    assert_eq!(runner.call_count(), 1);
}

#[test]
fn a_next_round_rework_skips_the_pre_build_setup() {
    let mut fx = Fixture::new();
    fx.config.setup = cmds(&["false"]);
    factory_engine::BoardStore::new(&fx.board_path, Duration::from_secs(5))
        .update_job("001", |j| {
            j.round = 2;
            Ok(())
        })
        .expect("round");
    std::fs::write(fx.job_dir.join("changes-r2.md"), "fix the setup").expect("findings");
    let runner = scripted(vec![change_effect("a.txt", 3)]);
    fx.engine(&runner).build_stage().expect("build");
    assert_eq!(runner.call_count(), 1);
}

#[test]
fn setup_runs_before_a_task_build() {
    let mut fx = two_tasks();
    fx.config.setup = cmds(&["false"]);
    let runner = scripted(vec![]);
    fx.engine(&runner).build_stage().expect("build");
    assert_eq!(fx.job().park_kind.as_deref(), Some("setup-failed"));
    assert_eq!(runner.call_count(), 0);
}

#[test]
fn setup_does_not_run_before_the_build_after_the_first_commit() {
    let mut fx = two_tasks();
    let runner = scripted(vec![change_effect("a.txt", 3), change_effect("b.txt", 2)]);
    fx.engine(&runner).build_stage().expect("task 1");
    fx.config.setup = cmds(&["false"]);
    fx.engine(&runner).build_stage().expect("task 2");
    assert_eq!(runner.call_count(), 2);
}

#[test]
fn a_setup_failure_records_the_checks_gate() {
    let mut fx = Fixture::new();
    fx.config.gate_record = true;
    let (fx, runner) = built(fx, &["false"]);
    fx.engine(&runner).checks_stage().expect("checks");
    assert_setup_gates(&fx, "setup failed: false");
}

/// Asserts one failed `checks` line with `checks` as its detail, and `format` and `lint` skipped.
fn assert_setup_gates(fx: &Fixture, checks: &str) {
    let lines = read(&fx.job_dir);
    for (gate, result, detail) in [
        (GateKey::Checks, GateResult::Fail, checks),
        (GateKey::Format, GateResult::Skipped, "setup failed"),
        (GateKey::Lint, GateResult::Skipped, "setup failed"),
    ] {
        let found: Vec<_> = lines.iter().filter(|l| l.gate == gate).collect();
        assert_eq!(found.len(), 1, "{lines:?}");
        assert_eq!(found[0].result, result, "{lines:?}");
        assert_eq!(found[0].detail, detail, "{lines:?}");
    }
}
