mod common;

use common::{scripted, scripted_roles, Effect, Fixture, RoleFailing, ScriptedRunner};
use factory_agent::{AgentRunner, StopReason};
use factory_core::{
    parse_verdict, AgentFile, Board, CheckRule, Config, Job, ParkKind, ResumeAt, ReviewState,
    Stage, Verdict,
};
use factory_engine::{Decision, ReviewRun, ReviewerExtra};
use std::sync::Arc;

/// A builder that writes one file and leaves it uncommitted.
fn change_effect() -> Effect {
    Box::new(|spec| {
        std::fs::write(spec.cwd.join("a.txt"), "line\n").expect("write change");
        "done".to_string()
    })
}

/// A fixture whose only rule plans the given format and lint commands over every path.
fn fixture_with_gates(format: &[&str], lint: &[&str]) -> Fixture {
    let mut fx = Fixture::new();
    fx.config.checks = vec![CheckRule {
        paths: vec!["**".into()],
        format: format.iter().map(|s| s.to_string()).collect(),
        lint: lint.iter().map(|s| s.to_string()).collect(),
        ..CheckRule::default()
    }];
    fx
}

/// Builds one changed file, then runs the final checks, which record the gates.
fn run_checks_over_one_file(fx: &Fixture) -> Job {
    let runner = scripted(vec![change_effect()]);
    let e = fx.engine(&runner);
    e.build_stage().expect("build");
    e.final_checks().expect("checks");
    fx.job()
}

const CODE_OK: &str = "- [minor] nit\nVERDICT: APPROVE";
const SECURITY_OK: &str = "No findings.\nVERDICT: APPROVE";
const SECURITY_BAD: &str = "- [blocker] SQL built from input at db.rs:10\nVERDICT: CHANGES";

fn reply(text: &'static str) -> Effect {
    Box::new(move |_| text.to_string())
}

/// An engine that holds the security agent file, so the review stage may run that role.
fn engine<'a>(fx: &'a Fixture, runner: &'a dyn AgentRunner) -> factory_engine::Engine<'a> {
    fx.engine(runner).with_agent_files(vec![AgentFile {
        name: "factory-security-reviewer.md".to_string(),
        content: "agent".to_string(),
    }])
}

/// Builds the files, passes the checks and gives the job one pending entry per role.
fn reviewed_fixture_with(mut fx: Fixture, reviewers: &[&str], files: &[&'static str]) -> Fixture {
    fx.config.reviewers = reviewers.iter().map(|s| s.to_string()).collect();
    let files: Vec<&'static str> = files.to_vec();
    let builder: Effect = Box::new(move |spec| {
        for f in &files {
            if let Some(parent) = std::path::Path::new(f).parent() {
                std::fs::create_dir_all(spec.cwd.join(parent)).expect("mkdir");
            }
            std::fs::write(spec.cwd.join(f), "x\n").expect("write");
        }
        "done".to_string()
    });
    let runner = scripted(vec![builder]);
    fx.engine(&runner).build_stage().expect("build");
    fx.engine(&runner).checks_stage().expect("checks");
    let mut board = Board::load(&fx.board_path).expect("load");
    let roles: Vec<String> = reviewers.iter().map(|s| s.to_string()).collect();
    board.find_mut("001").expect("job").set_reviewers(&roles);
    board.save(&fx.board_path).expect("save");
    fx
}

fn reviewed_fixture(reviewers: &[&str]) -> Fixture {
    reviewed_fixture_with(Fixture::new(), reviewers, &["a.txt"])
}

fn agent_calls(runner: &ScriptedRunner) -> usize {
    runner.specs_for("reviewer").len() + runner.specs_for("security-review").len()
}

#[test]
fn security_changes_start_a_fix_round_holding_its_findings() {
    let fx = reviewed_fixture(&["code", "security"]);
    let runner = scripted_roles(vec![
        ("reviewer", reply(CODE_OK)),
        ("security-review", reply(SECURITY_BAD)),
    ]);
    let e = engine(&fx, &runner);
    let outcome = e.review_stage().expect("review");
    assert_eq!(outcome.verdict, Verdict::Changes);
    assert!(matches!(outcome.decision, Decision::FixRound));
    let file = std::fs::read_to_string(&outcome.review_path).expect("file");
    assert!(file.contains("## security review") && file.contains("SQL built from input"));
    assert_eq!(parse_verdict(&file), Verdict::Changes);
    let job = fx.job();
    assert_eq!(job.reviews.get("code"), Some(&ReviewState::Pass));
    assert_eq!(job.reviews.get("security"), Some(&ReviewState::Changes));
    e.apply_decision(&outcome).expect("apply");
    let findings =
        std::fs::read_to_string(fx.job_dir.join("changes-r2.md")).expect("fix round findings");
    assert!(findings.contains("## security review") && findings.contains("SQL built from input"));
}

#[test]
fn both_reviewers_approve_and_the_job_merges() {
    let fx = reviewed_fixture(&["code", "security"]);
    let runner = scripted_roles(vec![
        ("reviewer", reply(CODE_OK)),
        ("security-review", reply(SECURITY_OK)),
    ]);
    let outcome = engine(&fx, &runner).review_stage().expect("review");
    assert_eq!(outcome.verdict, Verdict::Approve);
    assert!(matches!(outcome.decision, Decision::AutoMerge));
    let job = fx.job();
    assert_eq!(job.reviews.get("code"), Some(&ReviewState::Pass));
    assert_eq!(job.reviews.get("security"), Some(&ReviewState::Pass));
}

#[test]
fn both_roles_run_when_the_first_asks_for_changes() {
    let fx = reviewed_fixture(&["code", "security"]);
    let runner = scripted_roles(vec![
        ("reviewer", reply("- [blocker] bad\nVERDICT: CHANGES")),
        ("security-review", reply(SECURITY_OK)),
    ]);
    engine(&fx, &runner).review_stage().expect("review");
    assert_eq!(runner.specs_for("reviewer").len(), 1);
    assert_eq!(runner.specs_for("security-review").len(), 1);
}

#[test]
fn one_missing_verdict_is_a_fix_round() {
    let fx = reviewed_fixture(&["code", "security"]);
    let runner = scripted_roles(vec![
        ("reviewer", reply(CODE_OK)),
        ("security-review", reply("looks fine to me")),
    ]);
    let outcome = engine(&fx, &runner).review_stage().expect("review");
    assert_eq!(outcome.verdict, Verdict::Missing);
    assert!(matches!(outcome.decision, Decision::FixRound));
}

#[test]
fn the_review_file_has_one_section_per_role_and_one_verdict_line() {
    let fx = reviewed_fixture(&["code", "security"]);
    let runner = scripted_roles(vec![
        ("reviewer", reply(CODE_OK)),
        ("security-review", reply(SECURITY_BAD)),
    ]);
    let outcome = engine(&fx, &runner).review_stage().expect("review");
    let file = std::fs::read_to_string(&outcome.review_path).expect("file");
    let verdict_lines: Vec<&str> = file.lines().filter(|l| l.starts_with("VERDICT:")).collect();
    assert_eq!(verdict_lines, vec!["VERDICT: CHANGES"]);
    assert_eq!(file.lines().last(), Some("VERDICT: CHANGES"));
    assert!(file.contains("Role verdict: APPROVE") && file.contains("Role verdict: CHANGES"));
    assert!(file.contains("## code review\n- [minor] nit\nRole verdict: APPROVE\n"));
    assert_eq!(parse_verdict(&file), outcome.verdict);
    let raw_code = std::fs::read_to_string(fx.job_dir.join("review-code-r1.raw.md")).expect("raw");
    assert_eq!(raw_code, CODE_OK);
    let raw_sec =
        std::fs::read_to_string(fx.job_dir.join("review-security-r1.raw.md")).expect("raw");
    assert_eq!(raw_sec, SECURITY_BAD);
    let last = fx.job().last_review.expect("last review");
    assert_eq!(last.file, "review-code-r1.md");
    assert_eq!(last.blockers, 1);
}

#[test]
fn a_code_only_config_writes_the_review_file_as_before() {
    let fx = reviewed_fixture(&["code"]);
    let runner = scripted(vec![reply(CODE_OK)]);
    let outcome = engine(&fx, &runner).review_stage().expect("review");
    let file = std::fs::read_to_string(&outcome.review_path).expect("file");
    assert_eq!(file, CODE_OK);
    assert!(!fx.job_dir.join("review-code-r1.raw.md").exists());
    assert_eq!(agent_calls(&runner), 1);
}

#[test]
fn security_is_skipped_for_a_docs_only_round() {
    let fx = reviewed_fixture_with(
        Fixture::new(),
        &["code", "security"],
        &["docs/a.md", "docs/guide/b.md"],
    );
    let runner = scripted(vec![reply(CODE_OK)]);
    let outcome = engine(&fx, &runner).review_stage().expect("review");
    assert_eq!(
        fx.job().reviews.get("security"),
        Some(&ReviewState::Skipped)
    );
    assert_eq!(agent_calls(&runner), 1);
    let file = std::fs::read_to_string(&outcome.review_path).expect("file");
    assert_eq!(file, CODE_OK);
    assert_eq!(outcome.verdict, Verdict::Approve);
}

/// Reviews a round that changed only `files` and returns the calls made and the security state.
fn security_for(files: &[&'static str], code_paths: Option<Vec<String>>) -> (usize, ReviewState) {
    let mut base = Fixture::new();
    if let Some(code_paths) = code_paths {
        base.config.code_paths = code_paths;
    }
    let fx = reviewed_fixture_with(base, &["code", "security"], files);
    let runner = scripted_roles(vec![
        ("reviewer", reply(CODE_OK)),
        ("security-review", reply(SECURITY_OK)),
    ]);
    engine(&fx, &runner).review_stage().expect("review");
    let state = fx
        .job()
        .reviews
        .get("security")
        .cloned()
        .expect("security entry");
    (agent_calls(&runner), state)
}

#[test]
fn security_runs_when_only_a_workflow_file_changes() {
    let (calls, state) = security_for(&[".github/workflows/ci.yml"], Some(vec!["src/**".into()]));
    assert_eq!(calls, 2);
    assert_ne!(state, ReviewState::Skipped);
}

#[test]
fn security_runs_for_a_claude_settings_file() {
    assert_eq!(security_for(&[".claude/settings.json"], None).0, 2);
}

#[test]
fn security_runs_for_an_agent_file() {
    assert_eq!(
        security_for(&[".claude/agents/factory-builder.md"], None).0,
        2
    );
    let preset = "crates/factory-core/presets/rust/agents/factory-code-reviewer.md";
    assert_eq!(security_for(&[preset], None).0, 2);
}

#[test]
fn security_runs_for_claude_md() {
    assert_eq!(security_for(&["CLAUDE.md"], None).0, 2);
}

#[test]
fn security_runs_for_markdown_outside_docs() {
    assert_eq!(security_for(&["README.md"], None).0, 2);
    let command = "crates/factory-core/assets/global-command.md";
    assert_eq!(security_for(&[command], None).0, 2);
}

#[test]
fn a_sync_review_runs_the_code_reviewer_only() {
    let fx = reviewed_fixture(&["code", "security"]);
    let runner = scripted(vec![reply(CODE_OK)]);
    let outcome = engine(&fx, &runner)
        .review_stage_as(ReviewRun::Sync)
        .expect("review");
    assert_eq!(agent_calls(&runner), 1);
    assert_eq!(runner.specs_for("reviewer").len(), 1);
    assert_eq!(
        outcome.review_path.file_name().and_then(|n| n.to_str()),
        Some("review-code-r1-sync1.md")
    );
}

#[test]
fn security_usage_is_logged_under_its_own_role() {
    let fx = reviewed_fixture(&["code", "security"]);
    let runner = scripted_roles(vec![
        ("reviewer", reply(CODE_OK)),
        ("security-review", reply(SECURITY_OK)),
    ]);
    engine(&fx, &runner).review_stage().expect("review");
    let usage = std::fs::read_to_string(fx.job_dir.join("usage.jsonl")).expect("usage");
    assert!(usage.contains("\"security-review\""), "{usage}");
}

#[test]
fn a_missing_security_agent_parks_as_review_failed() {
    let fx = reviewed_fixture(&["code", "security"]);
    let runner = scripted_roles(vec![
        ("reviewer", reply(CODE_OK)),
        ("security-review", reply(SECURITY_OK)),
    ]);
    let outcome = fx.engine(&runner).review_stage().expect("review");
    assert_eq!(agent_calls(&runner), 0);
    assert_eq!(outcome.resume, Some(ResumeAt::Review));
    match outcome.decision {
        Decision::NeedsHuman { kind, reason } => {
            assert_eq!(kind, ParkKind::ReviewFailed);
            assert!(
                reason.contains("factory-security-reviewer.md not found"),
                "{reason}"
            );
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn a_risky_diff_still_goes_to_a_human_after_both_approve() {
    let mut base = Fixture::new();
    base.config.risk_paths = vec!["secrets/**".into()];
    let fx = reviewed_fixture_with(base, &["code", "security"], &["secrets/key.txt"]);
    let runner = scripted_roles(vec![
        ("reviewer", reply(CODE_OK)),
        ("security-review", reply(SECURITY_OK)),
    ]);
    let outcome = engine(&fx, &runner).review_stage().expect("review");
    assert_eq!(outcome.verdict, Verdict::Approve);
    match outcome.decision {
        Decision::NeedsHuman { kind, .. } => assert_eq!(kind, ParkKind::RiskyDiff),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn the_security_spec_uses_its_own_agent_role_and_rules() {
    let mut fx = Fixture::new();
    fx.config.security_rules = vec!["No shell calls.".to_string()];
    let runner = scripted(vec![]);
    let diff = fx.job_dir.join("diff.patch");
    let names = fx.job_dir.join("names.txt");
    let spec = fx.engine(&runner).security_spec_with_model(
        &fx.main,
        &diff,
        &names,
        1,
        &ReviewerExtra::default(),
        "claude-sonnet-5-5",
    );
    assert_eq!(spec.agent.as_deref(), Some("factory-security-reviewer"));
    assert_eq!(spec.role, "security-review");
    assert_eq!(spec.tools.as_deref(), Some("Read,Grep,Glob"));
    assert_eq!(spec.model.as_deref(), Some("claude-sonnet-5-5"));
    assert!(spec.prompt.contains("No shell calls."), "{}", spec.prompt);
}

#[test]
fn a_code_spec_is_unchanged() {
    let fx = Fixture::new();
    let runner = scripted(vec![]);
    let spec = fx.engine(&runner).reviewer_spec(
        &fx.main,
        &fx.job_dir.join("diff.patch"),
        &fx.job_dir.join("names.txt"),
        1,
        &[],
        &ReviewerExtra::default(),
    );
    assert_eq!(spec.agent.as_deref(), Some("factory-code-reviewer"));
    assert_eq!(spec.role, "reviewer");
}

#[test]
fn security_review_gets_the_reviewer_plugins_and_sandbox() {
    let config = Config::parse("reviewer_plugins = [\"x@market\"]\n").expect("parse");
    assert_eq!(config.plugins_for("reviewer"), ["x@market"]);
    assert_eq!(
        config.plugins_for("security-review"),
        config.plugins_for("reviewer")
    );
    assert_eq!(
        config.skill_allow_for("security-review"),
        config.skill_allow_for("reviewer")
    );
}

#[test]
fn format_and_lint_results_land_on_the_board_after_the_checks() {
    let fx = fixture_with_gates(&["true"], &["false"]);
    let job = run_checks_over_one_file(&fx);
    assert_eq!(job.reviews.get("format"), Some(&ReviewState::Pass));
    assert_eq!(job.reviews.get("lint"), Some(&ReviewState::Changes));
}

#[test]
fn a_gate_with_no_commands_has_no_entry() {
    let mut fx = Fixture::new();
    fx.config.checks = vec![CheckRule {
        paths: vec!["**".into()],
        commands: vec!["true".into()],
        ..CheckRule::default()
    }];
    let job = run_checks_over_one_file(&fx);
    assert!(!job.reviews.contains_key("format"), "{:?}", job.reviews);
    assert!(!job.reviews.contains_key("lint"), "{:?}", job.reviews);
}

#[test]
fn a_new_round_clears_the_gate_entries() {
    let fx = fixture_with_gates(&["true"], &["false"]);
    let runner = scripted(vec![change_effect()]);
    let e = fx.engine(&runner);
    e.build_stage().expect("build");
    e.final_checks().expect("checks");
    assert!(fx.job().reviews.contains_key("lint"));
    // The failing lint command makes the checks stage start a fix round.
    e.checks_stage().expect("checks stage");
    let job = fx.job();
    assert_eq!(job.stage, Stage::Build);
    assert_eq!(job.round, 2);
    assert!(!job.reviews.contains_key("format"), "{:?}", job.reviews);
    assert!(!job.reviews.contains_key("lint"), "{:?}", job.reviews);
    assert_eq!(job.reviews.get("code"), Some(&ReviewState::Pending));
}

#[test]
fn the_final_checks_record_the_gates_again() {
    let fx = fixture_with_gates(&["true"], &["echo lint"]);
    let runner = scripted(vec![change_effect()]);
    let e = fx.engine(&runner);
    e.build_stage().expect("build");
    e.checks_stage().expect("checks stage");
    assert_eq!(fx.job().reviews.get("lint"), Some(&ReviewState::Pass));
    let mut board = factory_core::Board::load(&fx.board_path).expect("load");
    let job = board.find_mut("001").expect("job");
    job.reviews.remove("format");
    job.reviews.remove("lint");
    board.save(&fx.board_path).expect("save");
    e.final_checks().expect("final checks");
    let job = fx.job();
    assert_eq!(job.reviews.get("format"), Some(&ReviewState::Pass));
    assert_eq!(job.reviews.get("lint"), Some(&ReviewState::Pass));
}

#[test]
fn a_failed_role_with_real_findings_starts_a_fix_round() {
    let fx = reviewed_fixture(&["code", "security"]);
    let inner = Arc::new(scripted_roles(vec![(
        "reviewer",
        reply("- [blocker] bad at a.txt:1\nVERDICT: CHANGES"),
    )]));
    let failing = RoleFailing::new("security-review", StopReason::Failed, 1, inner);
    let e = engine(&fx, &failing);
    let outcome = e.review_stage().expect("review");
    assert_eq!(outcome.verdict, Verdict::Changes);
    assert!(matches!(outcome.decision, Decision::FixRound));
    assert_eq!(outcome.resume, None);
    // The code reviewer asked for changes and the security run failed, so each shows its own state.
    assert_eq!(fx.job().reviews.get("code"), Some(&ReviewState::Changes));
    assert_eq!(fx.job().reviews.get("security"), Some(&ReviewState::Failed));
    e.apply_decision(&outcome).expect("apply");
    assert_eq!(fx.job().round, 2);
    let file = std::fs::read_to_string(&outcome.review_path).expect("file");
    assert!(
        file.contains(
            "run failed (failed): claude reported success: API Error: 401 Invalid API key"
        ),
        "{file}"
    );
}

#[test]
fn a_failed_role_with_an_approving_role_parks() {
    let fx = reviewed_fixture(&["code", "security"]);
    let inner = Arc::new(scripted_roles(vec![("reviewer", reply(CODE_OK))]));
    let failing = RoleFailing::new("security-review", StopReason::Stalled, 1, inner);
    let round = fx.job().round;
    let e = engine(&fx, &failing);
    let outcome = e.review_stage().expect("review");
    assert_eq!(outcome.verdict, Verdict::Missing);
    assert_eq!(outcome.resume, Some(ResumeAt::Review));
    match &outcome.decision {
        Decision::NeedsHuman { kind, .. } => assert_eq!(*kind, ParkKind::ReviewFailed),
        other => panic!("unexpected {other:?}"),
    }
    e.apply_decision(&outcome).expect("apply");
    let job = fx.job();
    assert_eq!(job.park_kind.as_deref(), Some("review-failed"));
    assert_eq!(job.park_resume, Some(ResumeAt::Review));
    assert_eq!(job.round, round);
    // The stalled role shows as failed, not as changes, and counts as having no verdict.
    assert_eq!(job.reviews.get("code"), Some(&ReviewState::Pass));
    assert_eq!(job.reviews.get("security"), Some(&ReviewState::Failed));
    assert_eq!(job.missing_reviews(), vec!["security"]);
    let file = std::fs::read_to_string(&outcome.review_path).expect("file");
    assert!(file.contains("run failed (stalled)"), "{file}");
}

fn diff_name(from: &str, to: &str) -> String {
    format!("review-{}..{}.diff", &from[..7], &to[..7])
}

#[test]
fn one_missing_role_keeps_the_old_start() {
    let fx = reviewed_fixture(&["code", "security"]);
    let runner = scripted_roles(vec![
        ("reviewer", reply("- [blocker] bad\nVERDICT: CHANGES")),
        ("security-review", reply("I looked at it.")),
        (
            "builder",
            Box::new(|spec| {
                std::fs::write(spec.cwd.join("b.txt"), "y\n").expect("write");
                "done".to_string()
            }),
        ),
        ("reviewer", reply(CODE_OK)),
        ("security-review", reply(SECURITY_OK)),
    ]);
    let e = engine(&fx, &runner);
    let outcome = e.review_stage().expect("review");
    e.apply_decision(&outcome).expect("apply");
    assert_eq!(fx.job().reviewed_head, None);
    e.build_stage().expect("build r2");
    e.checks_stage().expect("checks r2");
    let job = fx.job();
    let name = diff_name(&job.base.expect("base"), &job.head.expect("head"));
    e.review_stage().expect("review r2");
    for role in ["reviewer", "security-review"] {
        let prompt = runner.specs_for(role).pop().expect("spec").prompt;
        assert!(prompt.contains(&name), "{role}: {prompt}");
    }
}

/// A scripted runner that calls a hook before it plays the reply.
struct Hooked {
    inner: ScriptedRunner,
    hook: Box<dyn Fn(&factory_agent::AgentSpec) + Send + Sync>,
}

impl AgentRunner for Hooked {
    fn run(&self, spec: &factory_agent::AgentSpec) -> factory_agent::AgentRun {
        (self.hook)(spec);
        self.inner.run(spec)
    }
}

fn both_roles(security: &'static str) -> ScriptedRunner {
    scripted_roles(vec![
        ("reviewer", reply(CODE_OK)),
        ("security-review", reply(security)),
    ])
}

fn sleep_for(spec: &factory_agent::AgentSpec, role: &str, ms: u64) {
    if spec.role == role {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

fn agent_end<'a>(lines: &'a [serde_json::Value], role: &str) -> &'a serde_json::Value {
    lines
        .iter()
        .find(|l| l["event"] == "agent.end" && l["role"] == role)
        .unwrap_or_else(|| panic!("no agent.end for {role}: {lines:?}"))
}

#[test]
fn reviewers_run_at_the_same_time() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let fx = reviewed_fixture(&["code", "security"]);
    let live = Arc::new(AtomicUsize::new(0));
    let high = Arc::new(AtomicUsize::new(0));
    let (live_in, high_in) = (live.clone(), high.clone());
    let runner = Hooked {
        inner: both_roles(SECURITY_OK),
        hook: Box::new(move |_| {
            live_in.fetch_add(1, Ordering::SeqCst);
            let start = std::time::Instant::now();
            // The wait ends at the timeout, so a sequential build fails instead of hanging.
            while live_in.load(Ordering::SeqCst) < 2 && start.elapsed().as_secs() < 2 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            high_in.fetch_max(live_in.load(Ordering::SeqCst), Ordering::SeqCst);
            live_in.fetch_sub(1, Ordering::SeqCst);
        }),
    };
    engine(&fx, &runner).review_stage().expect("review");
    assert_eq!(high.load(Ordering::SeqCst), 2);
}

#[test]
fn merged_review_keeps_code_first_when_security_finishes_first() {
    let fx = reviewed_fixture(&["code", "security"]);
    let runner = Hooked {
        inner: both_roles(SECURITY_BAD),
        hook: Box::new(|spec| sleep_for(spec, "reviewer", 300)),
    };
    let outcome = engine(&fx, &runner).review_stage().expect("review");
    assert_eq!(outcome.verdict, Verdict::Changes);
    let file = std::fs::read_to_string(fx.job_dir.join("review-code-r1.md")).expect("file");
    let code_at = file.find("## code review").expect("code section");
    let security_at = file.find("## security review").expect("security section");
    assert!(code_at < security_at, "{file}");
    let job = fx.job();
    assert_eq!(job.reviews.get("code"), Some(&ReviewState::Pass));
    assert_eq!(job.reviews.get("security"), Some(&ReviewState::Changes));
}

#[test]
fn parallel_runs_log_their_own_duration() {
    let fx = reviewed_fixture(&["code", "security"]);
    let runner = Hooked {
        inner: both_roles(SECURITY_OK),
        hook: Box::new(|spec| sleep_for(spec, "reviewer", 1200)),
    };
    let (res, lines) = factory_telemetry::capture("info", || {
        tracing::info_span!("job", job_id = "001").in_scope(|| engine(&fx, &runner).review_stage())
    });
    res.expect("review");
    let code_ms = agent_end(&lines, "reviewer")["duration_ms"].as_u64();
    let security_ms = agent_end(&lines, "security-review")["duration_ms"].as_u64();
    assert!(code_ms.expect("ms") >= 1200, "{lines:?}");
    assert!(security_ms.expect("ms") < 1000, "{lines:?}");
}

#[test]
fn parallel_runs_keep_the_job_span() {
    let fx = reviewed_fixture(&["code", "security"]);
    let runner = Hooked {
        inner: both_roles(SECURITY_OK),
        hook: Box::new(|spec| tracing::info!(event = "test.run", role = %spec.role)),
    };
    let (res, lines) = factory_telemetry::capture("info", || {
        tracing::info_span!("job", job_id = "001").in_scope(|| engine(&fx, &runner).review_stage())
    });
    res.expect("review");
    let runs: Vec<_> = lines.iter().filter(|l| l["event"] == "test.run").collect();
    assert_eq!(runs.len(), 2, "{lines:?}");
    assert!(runs.iter().all(|l| l["job_id"] == "001"), "{runs:?}");
}

#[test]
fn lost_flag_starts_no_reviewer() {
    let fx = reviewed_fixture(&["code", "security"]);
    let runner = both_roles(SECURITY_OK);
    let flag = Arc::new(factory_engine::LostFlag::new());
    flag.set(factory_engine::LostReason::TakenOver);
    let err = engine(&fx, &runner)
        .with_lost(flag)
        .review_stage()
        .err()
        .expect("lost lease");
    assert!(err.to_string().contains("project is busy"), "{err}");
    assert_eq!(runner.call_count(), 0);
}

const SECURITY_LINE: &str = "security review model:";

fn model_fixture(over: u32, files: &[&'static str], on_size: bool) -> Fixture {
    let mut fx = Fixture::new();
    fx.config.reviewer_model = "sonnet".into();
    fx.config.reviewer_model_large = Some("opus".into());
    fx.config.reviewer_large_over_lines = over;
    fx.config.security_large_on_size = on_size;
    reviewed_fixture_with(fx, &["code", "security"], files)
}

/// Runs the review and returns the code model, the security model and the ledger.
fn review_models(fx: &Fixture) -> (Option<String>, Option<String>, String) {
    let runner = scripted_roles(vec![
        ("reviewer", reply(CODE_OK)),
        ("security-review", reply(SECURITY_OK)),
    ]);
    engine(fx, &runner).review_stage().expect("review");
    let model = |role: &str| runner.specs_for(role).pop().and_then(|s| s.model);
    (model("reviewer"), model("security-review"), fx.ledger())
}

#[test]
fn a_large_safe_diff_reviews_security_on_the_normal_model() {
    let fx = model_fixture(1, &["a.txt", "b.txt"], false);
    let (code, security, ledger) = review_models(&fx);
    assert_eq!(code.as_deref(), Some("opus"));
    assert_eq!(security.as_deref(), Some("sonnet"));
    assert!(
        ledger.contains(
            "Ruling: security review model: sonnet (size only, security_large_on_size is off)"
        ),
        "{ledger}"
    );
}

#[test]
fn security_large_on_size_keeps_the_large_model() {
    let fx = model_fixture(1, &["a.txt", "b.txt"], true);
    let (code, security, ledger) = review_models(&fx);
    assert_eq!(code.as_deref(), Some("opus"));
    assert_eq!(security.as_deref(), Some("opus"));
    assert!(!ledger.contains(SECURITY_LINE), "{ledger}");
}

#[test]
fn a_risky_diff_gives_both_reviewers_the_large_model() {
    let fx = model_fixture(1, &["src-tauri/src/lib.rs", "a.txt"], false);
    let (code, security, ledger) = review_models(&fx);
    assert_eq!(code.as_deref(), Some("opus"));
    assert_eq!(security.as_deref(), Some("opus"));
    assert!(!ledger.contains(SECURITY_LINE), "{ledger}");
}

#[test]
fn a_job_model_wins_for_both_reviewers() {
    let fx = model_fixture(1, &["a.txt", "b.txt"], false);
    let mut board = Board::load(&fx.board_path).expect("load");
    board.find_mut("001").expect("job").model = Some("claude-opus-5-5".to_string());
    board.save(&fx.board_path).expect("save");
    let (code, security, ledger) = review_models(&fx);
    assert_eq!(code.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(security.as_deref(), Some("claude-opus-5-5"));
    assert!(!ledger.contains(SECURITY_LINE), "{ledger}");
}

#[test]
fn with_no_large_model_there_is_no_security_line() {
    let mut fx = Fixture::new();
    fx.config.reviewer_model = "sonnet".into();
    fx.config.reviewer_model_large = None;
    fx.config.reviewer_large_over_lines = 1;
    let fx = reviewed_fixture_with(fx, &["code", "security"], &["a.txt", "b.txt"]);
    let (code, security, ledger) = review_models(&fx);
    assert_eq!(code.as_deref(), Some("sonnet"));
    assert_eq!(security.as_deref(), Some("sonnet"));
    assert!(!ledger.contains(SECURITY_LINE), "{ledger}");
}

#[test]
fn a_skipped_security_review_writes_no_model_line() {
    let fx = model_fixture(1, &["docs/a.md", "docs/guide/b.md"], false);
    let (code, security, ledger) = review_models(&fx);
    assert_eq!(code.as_deref(), Some("opus"));
    assert_eq!(security, None);
    assert!(!ledger.contains(SECURITY_LINE), "{ledger}");
}
