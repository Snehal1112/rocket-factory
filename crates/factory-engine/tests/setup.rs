mod common;

use std::path::PathBuf;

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

#[test]
fn a_setup_failure_records_the_checks_gate() {
    let mut fx = Fixture::new();
    fx.config.gate_record = true;
    let (fx, runner) = built(fx, &["false"]);
    fx.engine(&runner).checks_stage().expect("checks");
    let lines = read(&fx.job_dir);
    for (gate, result, detail) in [
        (GateKey::Checks, GateResult::Fail, "setup failed: false"),
        (GateKey::Format, GateResult::Skipped, "setup failed"),
        (GateKey::Lint, GateResult::Skipped, "setup failed"),
    ] {
        let found: Vec<_> = lines.iter().filter(|l| l.gate == gate).collect();
        assert_eq!(found.len(), 1, "{lines:?}");
        assert_eq!(found[0].result, result, "{lines:?}");
        assert_eq!(found[0].detail, detail, "{lines:?}");
    }
}
