mod common;

use common::{scripted, Effect, Fixture, RoleFailing, ScriptedRunner};
use factory_agent::StopReason;
use factory_core::{BudgetState, DiffClass, ResumeAt, Stage, Verdict};
use factory_engine::{decide, DecideInput, Decision, ReviewerExtra, StageOutcome};
use std::sync::Arc;

fn input(verdict: &Verdict) -> DecideInput<'_> {
    DecideInput {
        checks_ok: true,
        verdict,
        class: DiffClass::Normal,
        risky_summary: String::new(),
        diff_lines: 100,
        diff_cap: 4000,
        budget: BudgetState::Ok,
        round: 1,
        fix_rounds: 2,
        rework_base: 0,
        role_failed: false,
    }
}

fn risky_input(v: &Verdict) -> DecideInput<'_> {
    let mut i = input(v);
    i.class = DiffClass::Risky;
    i.risky_summary = "risky paths (1): src-tauri/src/lib.rs".into();
    i
}

#[test]
fn clean_normal_diff_auto_merges() {
    assert_eq!(decide(&input(&Verdict::Approve)), Decision::AutoMerge);
}

#[test]
fn doc_only_diff_auto_merges() {
    let v = Verdict::Approve;
    let mut i = input(&v);
    i.class = DiffClass::DocOnly;
    assert_eq!(decide(&i), Decision::AutoMerge);
}

#[test]
fn risky_approve_needs_a_human() {
    let v = Verdict::Approve;
    match decide(&risky_input(&v)) {
        Decision::NeedsHuman { reason: r, kind } => {
            assert!(r.starts_with("risky diff: "), "{r}");
            assert!(r.contains("src-tauri/src/lib.rs"), "{r}");
            assert_eq!(kind, factory_core::ParkKind::RiskyDiff);
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn risky_changes_gets_a_fix_round_then_changes_remain() {
    let v = Verdict::Changes;
    let mut i = risky_input(&v);
    assert_eq!(decide(&i), Decision::FixRound);
    i.round = 3;
    assert!(matches!(
        decide(&i),
        Decision::NeedsHuman {
            kind: factory_core::ParkKind::ChangesRemain,
            ..
        }
    ));
}

#[test]
fn risky_failing_checks_get_a_fix_round() {
    let v = Verdict::Approve;
    let mut i = risky_input(&v);
    i.checks_ok = false;
    assert_eq!(decide(&i), Decision::FixRound);
}

#[test]
fn risky_budget_stop_and_cap_come_first() {
    let v = Verdict::Changes;
    let mut i = risky_input(&v);
    i.budget = BudgetState::Stop;
    assert!(matches!(
        decide(&i),
        Decision::NeedsHuman {
            kind: factory_core::ParkKind::BudgetStopped,
            ..
        }
    ));
    let mut i = risky_input(&v);
    i.diff_lines = 5000;
    assert!(matches!(
        decide(&i),
        Decision::NeedsHuman {
            kind: factory_core::ParkKind::DiffTooLarge,
            ..
        }
    ));
}

#[test]
fn zero_rounds_for_risky_parks_at_once() {
    let changes = Verdict::Changes;
    let mut i = risky_input(&changes);
    i.fix_rounds = 0;
    assert!(matches!(
        decide(&i),
        Decision::NeedsHuman {
            kind: factory_core::ParkKind::ChangesRemain,
            ..
        }
    ));
    let approve = Verdict::Approve;
    let mut i = risky_input(&approve);
    i.fix_rounds = 0;
    assert!(matches!(
        decide(&i),
        Decision::NeedsHuman {
            kind: factory_core::ParkKind::RiskyDiff,
            ..
        }
    ));
}

#[test]
fn rework_base_resets_the_count() {
    let v = Verdict::Changes;
    let mut i = input(&v);
    i.round = 4;
    i.rework_base = 3;
    assert_eq!(decide(&i), Decision::FixRound);
    i.rework_base = 0;
    assert!(matches!(
        decide(&i),
        Decision::NeedsHuman {
            kind: factory_core::ParkKind::ChangesRemain,
            ..
        }
    ));
}

#[test]
fn stopped_budget_needs_a_human() {
    let v = Verdict::Approve;
    let mut i = input(&v);
    i.budget = BudgetState::Stop;
    assert!(
        matches!(decide(&i), Decision::NeedsHuman { reason: r, kind } if r.contains("budget") && kind == factory_core::ParkKind::BudgetStopped)
    );
}

#[test]
fn warn_budget_still_merges() {
    let v = Verdict::Approve;
    let mut i = input(&v);
    i.budget = BudgetState::Warn;
    assert_eq!(decide(&i), Decision::AutoMerge);
}

#[test]
fn diff_over_cap_needs_a_human() {
    let v = Verdict::Approve;
    let mut i = input(&v);
    i.diff_lines = 4001;
    assert!(
        matches!(decide(&i), Decision::NeedsHuman { reason: r, kind } if r.contains("cap") && kind == factory_core::ParkKind::DiffTooLarge)
    );
}

#[test]
fn failing_checks_give_a_fix_round_then_a_human() {
    let v = Verdict::Approve;
    let mut i = input(&v);
    i.checks_ok = false;
    assert_eq!(decide(&i), Decision::FixRound);
    i.round = 3;
    assert!(
        matches!(decide(&i), Decision::NeedsHuman { reason: r, kind } if r.contains("fix rounds") && kind == factory_core::ParkKind::ChecksFailed)
    );
}

#[test]
fn changes_and_missing_verdicts_give_a_fix_round_then_a_human() {
    for v in [Verdict::Changes, Verdict::Missing] {
        let mut i = input(&v);
        assert_eq!(decide(&i), Decision::FixRound);
        i.round = 3;
        assert!(matches!(
            decide(&i),
            Decision::NeedsHuman {
                kind: factory_core::ParkKind::ChangesRemain,
                ..
            }
        ));
    }
}

fn build_and_pass_checks(fx: &Fixture, files: &[&'static str]) -> ScriptedRunner {
    let effects: Vec<Effect> = vec![Box::new({
        let files: Vec<&'static str> = files.to_vec();
        move |spec| {
            for f in &files {
                if let Some(parent) = std::path::Path::new(f).parent() {
                    std::fs::create_dir_all(spec.cwd.join(parent)).expect("mkdir");
                }
                std::fs::write(spec.cwd.join(f), "x\n").expect("write");
            }
            "done".to_string()
        }
    })];
    let runner = scripted(effects);
    fx.engine(&runner).build_stage().expect("build");
    // The review stage reads the checks.md that the checks stage wrote.
    fx.engine(&runner).checks_stage().expect("checks");
    runner
}

fn reviewer(reply: &'static str) -> ScriptedRunner {
    scripted(vec![Box::new(move |_| reply.to_string())])
}

#[test]
fn the_reviewer_prompt_carries_the_kb_line_only_when_set() {
    for kb in [Some("/kb/rocketapi"), None] {
        let mut fx = Fixture::new();
        fx.config.kb_path = kb.map(String::from);
        build_and_pass_checks(&fx, &["a.txt"]);
        let rr = reviewer("ok\nVERDICT: APPROVE");
        fx.engine(&rr).review_stage().expect("review");
        let spec = rr.last_spec().expect("spec");
        assert_eq!(
            spec.allowed_tools,
            vec!["Read".to_string(), "Grep".to_string(), "Glob".to_string()]
        );
        match kb {
            Some(dir) => {
                assert!(
                    spec.prompt.contains(&format!("Knowledge base: {dir}")),
                    "{}",
                    spec.prompt
                );
                assert!(spec.prompt.contains("README.md"));
                assert_eq!(spec.add_dirs, vec![std::path::PathBuf::from(dir)]);
            }
            None => {
                assert!(!spec.prompt.contains("Knowledge base"));
                assert!(spec.add_dirs.is_empty());
            }
        }
    }
}

#[test]
fn reviewer_spec_is_read_only_and_tells_it_to_page_the_diff() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let rr = reviewer("ok\nVERDICT: APPROVE");
    let e = fx.engine(&rr);
    let job_dir = fx.job_dir.clone();
    e.review_stage().expect("review");
    let spec = rr.last_spec().expect("a spec was recorded");
    assert_eq!(spec.role, "reviewer");
    assert_eq!(spec.model, Some(fx.config.reviewer_model.clone()));
    assert_eq!(
        spec.allowed_tools,
        vec!["Read".to_string(), "Grep".to_string(), "Glob".to_string()]
    );
    assert_eq!(spec.tools, Some("Read,Grep,Glob".to_string()));
    // The reviewer has no Skill tool, so the skill list would only cost tokens.
    assert!(spec.disable_slash_commands);
    assert_eq!(spec.agent, Some("factory-code-reviewer".to_string()));
    assert_eq!(spec.budget_weighted, Some(fx.config.budget_weighted));
    assert!(spec.prompt.contains("offset"));
    assert!(spec.prompt.contains("1500"));
    assert!(spec.prompt.contains("60 lines"));
    assert!(job_dir.join("review-code-r1.md").exists());
}

#[test]
fn reviewer_prompt_names_the_spec_and_the_earlier_findings_when_they_exist() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    // Round 1 has no spec file and no earlier findings, so neither is named.
    let rr = reviewer("ok\nVERDICT: APPROVE");
    fx.engine(&rr).review_stage().expect("review");
    let prompt = rr.last_spec().expect("spec").prompt;
    assert!(!prompt.contains("The spec is at"), "{prompt}");
    assert!(!prompt.contains("findings of round"), "{prompt}");
    // With a spec and a round 1 review on disk, a round 2 reviewer is pointed at both.
    std::fs::write(fx.job_dir.join("spec.md"), "# Spec\n").expect("spec");
    std::fs::write(fx.job_dir.join("review-code-r1.md"), "1. [blocker] x\n")
        .expect("earlier review");
    let spec = fx.engine(&rr).reviewer_spec(
        &fx.main,
        &fx.job_dir.join("d.diff"),
        &fx.job_dir.join("n.txt"),
        2,
        &[],
        &ReviewerExtra::default(),
    );
    assert!(
        spec.prompt.contains(&format!(
            "The spec is at {}",
            fx.job_dir.join("spec.md").display()
        )),
        "{}",
        spec.prompt
    );
    assert!(spec.prompt.contains("review-code-r1.md"), "{}", spec.prompt);
}

/// The round 1 reviewer prompt with the given user note files in the job folder.
fn prompt_with_user_notes(note_files: &[&str]) -> (Fixture, String) {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    for name in note_files {
        std::fs::write(fx.job_dir.join(name), "use a shorter name").expect("note");
    }
    let rr = reviewer("ok\nVERDICT: APPROVE");
    let spec = fx.engine(&rr).reviewer_spec(
        &fx.main,
        &fx.job_dir.join("d.diff"),
        &fx.job_dir.join("n.txt"),
        1,
        &[],
        &ReviewerExtra::default(),
    );
    (fx, spec.prompt)
}

#[test]
fn reviewer_prompt_names_the_user_note_when_it_exists() {
    let (fx, prompt) = prompt_with_user_notes(&["user-note-r1.md"]);
    let want = format!(
        "The user's note for this round is at {}. It is the user's instruction: do not raise a finding only because the diff follows it. If following it leaves the code wrong or a rule broken, report that as a finding and name the note.\n",
        fx.job_dir.join("user-note-r1.md").display()
    );
    assert!(prompt.contains(&want), "{prompt}");
}

#[test]
fn reviewer_prompt_ignores_the_note_of_another_round() {
    let (_fx, prompt) = prompt_with_user_notes(&["user-note-r2.md"]);
    assert!(!prompt.contains("user's note"), "{prompt}");
}

#[test]
fn reviewer_prompt_has_no_note_line_without_the_file() {
    let (_fx, prompt) = prompt_with_user_notes(&[]);
    assert!(!prompt.contains("user's note"), "{prompt}");
}

#[test]
fn reviewer_rules_come_from_the_config_and_are_absent_by_default() {
    let mut fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let rr = reviewer("ok\nVERDICT: APPROVE");
    let none = fx.engine(&rr).reviewer_spec(
        &fx.main,
        &fx.job_dir.join("d.diff"),
        &fx.job_dir.join("n.txt"),
        1,
        &fx.config.reviewer_rules,
        &ReviewerExtra::default(),
    );
    for banned in ["unwrap", "shadcn", ".claude/rules", "DDD"] {
        assert!(
            !none.prompt.contains(banned),
            "{banned} leaked: {}",
            none.prompt
        );
    }
    fx.config.reviewer_rules = vec![
        "Check the error handling.".into(),
        "Check the naming.".into(),
    ];
    fx.engine(&rr).review_stage().expect("review");
    let prompt = rr.last_spec().expect("spec").prompt;
    assert!(
        prompt.contains("Check the error handling. Check the naming."),
        "{prompt}"
    );
}

#[test]
fn approve_on_a_normal_diff_is_auto_merge_and_apply_sets_approve() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let rr = reviewer("fine\nVERDICT: APPROVE");
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    assert_eq!(out.decision, Decision::AutoMerge);
    assert_eq!(
        e.apply_decision(&out).expect("apply"),
        StageOutcome::Advanced(Stage::Approve)
    );
    assert_eq!(fx.job().stage, Stage::Approve);
    let md = std::fs::read_to_string(fx.job_dir.join("checks.md")).expect("checks.md");
    assert!(md.contains("PASS"), "{md}");
}

#[test]
fn verdict_not_on_the_last_line_counts_as_changes() {
    for reply in [
        "VERDICT: APPROVE\nbut also this",
        "```\nVERDICT: APPROVE\n```",
        "verdict: approve",
        "looks good",
    ] {
        let fx = Fixture::new();
        build_and_pass_checks(&fx, &["a.txt"]);
        let rr = reviewer(reply);
        let out = fx.engine(&rr).review_stage().expect("review");
        assert_eq!(out.verdict, Verdict::Missing, "{reply}");
        assert_eq!(out.decision, Decision::FixRound, "{reply}");
    }
}

#[test]
fn changes_verdict_starts_a_fix_round_with_the_review_text() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let rr = reviewer("1. [blocker] src/a.rs:3 bad\nVERDICT: CHANGES");
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    assert_eq!(out.decision, Decision::FixRound);
    assert_eq!(
        e.apply_decision(&out).expect("apply"),
        StageOutcome::Advanced(Stage::Build)
    );
    let job = fx.job();
    assert_eq!(job.round, 2);
    assert_eq!(job.fix_source.as_deref(), Some("review"));
    let findings = std::fs::read_to_string(fx.job_dir.join("changes-r2.md")).expect("findings");
    assert!(findings.contains("[blocker] src/a.rs:3"), "{findings}");
}

#[test]
fn risky_diff_with_approve_needs_a_human_naming_the_path() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["src-tauri/src/lib.rs"]);
    let rr = reviewer("fine\nVERDICT: APPROVE");
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    match &out.decision {
        Decision::NeedsHuman { reason: r, kind } => {
            assert!(r.contains("src-tauri/src/lib.rs"), "{r}");
            assert_eq!(*kind, factory_core::ParkKind::RiskyDiff);
        }
        other => panic!("unexpected {other:?}"),
    }
    assert!(matches!(
        e.apply_decision(&out).expect("apply"),
        StageOutcome::NeedsHuman(_)
    ));
    assert_eq!(fx.job().stage, Stage::NeedsHuman);
    // The reviewer ran, so the park offers a plain approve.
    let rec = factory_core::ParkRecord::read(&fx.job_dir).expect("park.json");
    assert_eq!(
        rec.next,
        vec!["factory approve 001", "factory rework 001 <note>"]
    );
}

#[test]
fn final_check_failure_blocks_auto_merge() {
    let mut fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let rr = reviewer("fine\nVERDICT: APPROVE");
    // The checks pass during review, then the mapped command starts failing.
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    assert_eq!(out.decision, Decision::AutoMerge);
    fx.config.checks = vec![factory_core::CheckRule {
        paths: vec!["**".into()],
        commands: vec!["false".into()],
        ..factory_core::CheckRule::default()
    }];
    let e2 = fx.engine(&rr);
    assert_eq!(
        e2.apply_decision(&out).expect("apply"),
        StageOutcome::Advanced(Stage::Build)
    );
    assert_eq!(fx.job().round, 2);
}

fn code_review_state(fx: &Fixture) -> factory_core::ReviewState {
    fx.job()
        .reviews
        .get("code")
        .copied()
        .expect("code review state")
}

#[test]
fn review_state_is_running_during_the_run_and_pass_after_approve() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let board = fx.board_path.clone();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(None));
    let seen_in = seen.clone();
    let rr = scripted(vec![Box::new(move |_| {
        let state = factory_core::Board::load(&board).ok().and_then(|b| {
            b.find("001")
                .ok()
                .and_then(|j| j.reviews.get("code").copied())
        });
        if let Ok(mut g) = seen_in.lock() {
            *g = state;
        }
        "ok\nVERDICT: APPROVE".to_string()
    })]);
    let e = fx.engine(&rr);
    e.review_stage().expect("review");
    let during = seen.lock().map(|g| *g).unwrap_or(None);
    assert_eq!(during, Some(factory_core::ReviewState::Running));
    assert_eq!(code_review_state(&fx), factory_core::ReviewState::Pass);
}

#[test]
fn review_state_is_changes_after_changes_and_after_a_missing_verdict() {
    for reply in ["bad\nVERDICT: CHANGES", "no verdict line here"] {
        let fx = Fixture::new();
        build_and_pass_checks(&fx, &["a.txt"]);
        let rr = reviewer(reply);
        let e = fx.engine(&rr);
        e.review_stage().expect("review");
        assert_eq!(
            code_review_state(&fx),
            factory_core::ReviewState::Changes,
            "{reply}"
        );
    }
}

#[test]
fn a_fix_round_resets_the_review_state() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let rr = reviewer("bad\nVERDICT: CHANGES");
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    assert_eq!(code_review_state(&fx), factory_core::ReviewState::Changes);
    e.apply_decision(&out).expect("apply");
    assert_eq!(fx.job().stage, Stage::Build);
    assert_eq!(code_review_state(&fx), factory_core::ReviewState::Pending);
}

const FOCUS_PLAN: &str = "# P\n\nIntro line.\n\n## Review Focus\n\nCheck the lease handling.\n\n### Task 1: first thing\n\nBODY-MARKER one\n";

fn review_prompt_for(plan: &str, ledger: &str) -> String {
    let fx = Fixture::new();
    std::fs::write(&fx.plan_file, plan).expect("plan");
    build_and_pass_checks(&fx, &["a.txt"]);
    let mut text = std::fs::read_to_string(fx.job_dir.join("progress.md")).unwrap_or_default();
    text.push_str(ledger);
    std::fs::write(fx.job_dir.join("progress.md"), text).expect("ledger");
    let rr = reviewer("ok\nVERDICT: APPROVE");
    fx.engine(&rr).review_stage().expect("review");
    rr.last_spec().expect("spec").prompt
}

#[test]
fn the_reviewer_prompt_carries_focus_notes_and_outline() {
    let ledger = "Ruling: builder task 1: kept the old name\nRuling: builder task 1 concerns: slow query\nRuling: other thing\n";
    let prompt = review_prompt_for(FOCUS_PLAN, ledger);
    assert!(prompt.contains("Check the lease handling."), "{prompt}");
    assert_eq!(
        prompt.matches("Check the lease handling.").count(),
        1,
        "{prompt}"
    );
    assert!(
        prompt.contains("\nbuilder task 1: kept the old name"),
        "{prompt}"
    );
    assert!(
        prompt.contains("builder task 1 concerns: slow query"),
        "{prompt}"
    );
    assert!(!prompt.contains("other thing"), "{prompt}");
    assert!(
        prompt.contains("### Task 1: first thing") && prompt.contains("Intro line."),
        "{prompt}"
    );
    assert!(!prompt.contains("BODY-MARKER"), "{prompt}");
    assert!(!prompt.contains("## Review Focus"), "{prompt}");
    assert!(prompt.contains("Read the diff in pages"), "{prompt}");
    assert!(prompt.contains("VERDICT: APPROVE"), "{prompt}");
}

#[test]
fn a_plan_without_review_focus_has_no_empty_section() {
    let prompt = review_prompt_for(
        "# P\n\nIntro line.\n\n### Task 1: first thing\n\nbody\n",
        "",
    );
    assert!(!prompt.contains("Review focus"), "{prompt}");
    assert!(prompt.contains("### Task 1: first thing"), "{prompt}");
}

#[test]
fn the_reviewer_spec_is_strict_and_capped() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let rr = reviewer("ok\nVERDICT: APPROVE");
    fx.engine(&rr).review_stage().expect("review");
    let spec = rr.last_spec().expect("a spec was recorded");
    assert!(spec.strict_mcp);
    assert_eq!(spec.max_turns, Some(factory_engine::REVIEWER_MAX_TURNS));
    assert_eq!(spec.max_turns, Some(40));
}

fn model_of_review(fx: &Fixture, files: &[&'static str]) -> Option<String> {
    build_and_pass_checks(fx, files);
    let rr = reviewer("ok\nVERDICT: APPROVE");
    fx.engine(&rr).review_stage().expect("review");
    rr.last_spec().expect("spec").model
}

fn large_fixture(over: u32) -> Fixture {
    let mut fx = Fixture::new();
    fx.config.reviewer_model = "sonnet".into();
    fx.config.reviewer_model_large = Some("opus".into());
    fx.config.reviewer_large_over_lines = over;
    fx
}

#[test]
fn a_risky_diff_uses_the_large_model_when_set() {
    let fx = large_fixture(800);
    assert_eq!(
        model_of_review(&fx, &["src-tauri/src/lib.rs"]),
        Some("opus".to_string())
    );
}

#[test]
fn a_diff_over_the_line_threshold_uses_the_large_model() {
    // Two files of one line each change two lines. At the threshold the normal model stays, one over it switches.
    let at = large_fixture(2);
    assert_eq!(
        model_of_review(&at, &["a.txt", "b.txt"]),
        Some("sonnet".to_string())
    );
    let over = large_fixture(1);
    assert_eq!(
        model_of_review(&over, &["a.txt", "b.txt"]),
        Some("opus".to_string())
    );
}

#[test]
fn a_small_safe_diff_uses_the_normal_model() {
    let fx = large_fixture(800);
    assert_eq!(model_of_review(&fx, &["a.txt"]), Some("sonnet".to_string()));
}

#[test]
fn with_no_large_model_set_nothing_changes() {
    for (files, over) in [
        (vec!["a.txt"], 800),
        (vec!["a.txt", "b.txt"], 1),
        (vec!["src-tauri/src/lib.rs"], 800),
    ] {
        let mut fx = large_fixture(over);
        fx.config.reviewer_model_large = None;
        assert_eq!(
            model_of_review(&fx, &files),
            Some("sonnet".to_string()),
            "{files:?}"
        );
        let ledger = std::fs::read_to_string(fx.job_dir.join("progress.md")).unwrap_or_default();
        assert!(!ledger.contains("review model:"), "{ledger}");
    }
}

#[test]
fn the_choice_is_written_to_the_ledger() {
    let fx = large_fixture(800);
    model_of_review(&fx, &["src-tauri/src/lib.rs"]);
    let ledger = std::fs::read_to_string(fx.job_dir.join("progress.md")).expect("ledger");
    assert!(
        ledger.contains("review model: opus (risky diff)"),
        "{ledger}"
    );
    let fx = large_fixture(1);
    model_of_review(&fx, &["a.txt", "b.txt"]);
    let ledger = std::fs::read_to_string(fx.job_dir.join("progress.md")).expect("ledger");
    assert!(
        ledger.contains("review model: opus (2 changed lines, over 1)"),
        "{ledger}"
    );
}

fn direct_prompt(round: u32, extra: &ReviewerExtra) -> String {
    direct_prompt_with(round, extra, &["review-code-r1.md"])
}

/// The prompt for a round when the given files exist in the job dir.
fn direct_prompt_with(round: u32, extra: &ReviewerExtra, files: &[&str]) -> String {
    let fx = Fixture::new();
    for f in files {
        std::fs::write(fx.job_dir.join(f), "1. [blocker] x\n").expect("write");
    }
    // The newest review file is the board's last review.
    let latest = files
        .iter()
        .filter_map(|f| {
            let n = f.strip_prefix("review-code-r")?.strip_suffix(".md")?;
            Some((n.parse::<u32>().ok()?, *f))
        })
        .max();
    if let Some((round, file)) = latest {
        let mut board = factory_core::Board::load(&fx.board_path).expect("load");
        board.find_mut("001").expect("job").last_review = Some(factory_core::LastReview {
            round,
            verdict: "changes".into(),
            blockers: 1,
            file: file.into(),
            source: "build".into(),
        });
        board.save(&fx.board_path).expect("save");
    }
    let rr = reviewer("ok\nVERDICT: APPROVE");
    fx.engine(&rr)
        .reviewer_spec(
            &fx.main,
            &fx.job_dir.join("d.diff"),
            &fx.job_dir.join("n.txt"),
            round,
            &[],
            extra,
        )
        .prompt
}

#[test]
fn the_reviewer_prompt_has_the_vision_document_rule_and_declined_to_judge_and_grades() {
    let prompt = direct_prompt(1, &ReviewerExtra::default());
    assert!(prompt.contains("vision document"), "{prompt}");
    assert!(prompt.contains("reasonable person"), "{prompt}");
    assert!(prompt.contains("Declined to judge"), "{prompt}");
    for grade in ["Critical", "Important", "Minor"] {
        assert!(prompt.contains(grade), "{grade}: {prompt}");
    }
    assert!(
        prompt.contains("[blocker]") && prompt.contains("[minor]"),
        "{prompt}"
    );
    assert!(prompt.contains("Any blocker means CHANGES"), "{prompt}");
    assert!(prompt.contains("you do not dispatch subagents"), "{prompt}");
    assert!(
        prompt.contains("`VERDICT: APPROVE` or `VERDICT: CHANGES`"),
        "{prompt}"
    );
}

#[test]
fn round_two_carries_the_scoped_rereview_rule_and_round_one_does_not() {
    let one = direct_prompt(1, &ReviewerExtra::default());
    assert!(!one.contains("Out-of-scope observations"), "{one}");
    assert!(!one.contains("fix diff only"), "{one}");
    let two = direct_prompt(2, &ReviewerExtra::default());
    assert!(two.contains("Out-of-scope observations"), "{two}");
    assert!(two.contains("fix diff only"), "{two}");
    assert!(two.contains("verdict for each earlier finding"), "{two}");
    assert!(two.contains("without changing the verdict"), "{two}");
}

#[test]
fn round_two_still_carries_review_focus() {
    let extra = ReviewerExtra {
        focus: Some("Check the lease handling.".into()),
        notes: vec!["builder task 1: kept the old name".into()],
        plan_outline: String::new(),
        no_tests: false,
        no_change: false,
        wider: false,
    };
    let prompt = direct_prompt(2, &extra);
    assert!(prompt.contains("Check the lease handling."), "{prompt}");
    assert!(
        prompt.contains("builder task 1: kept the old name"),
        "{prompt}"
    );
    assert!(prompt.contains("Out-of-scope observations"), "{prompt}");
}

#[test]
fn round_one_has_no_rereview_line() {
    let prompt = direct_prompt_with(1, &ReviewerExtra::default(), &[]);
    assert!(!prompt.contains("scoped re-review"), "{prompt}");
    assert!(!prompt.contains("Check that each was fixed"), "{prompt}");
}

#[test]
fn rereview_uses_the_latest_review_file() {
    let extra = ReviewerExtra {
        focus: Some("Check the lease handling.".into()),
        notes: vec!["builder task 1: kept the old name".into()],
        plan_outline: String::new(),
        no_tests: false,
        no_change: false,
        wider: false,
    };
    let prompt = direct_prompt_with(3, &extra, &["review-code-r1.md"]);
    assert!(prompt.contains("scoped re-review"), "{prompt}");
    assert!(
        prompt.contains("The findings of round 1 are at "),
        "{prompt}"
    );
    assert!(prompt.contains("review-code-r1.md"), "{prompt}");
    assert!(prompt.contains("Check the lease handling."), "{prompt}");
    assert!(
        prompt.contains("builder task 1: kept the old name"),
        "{prompt}"
    );
}

#[test]
fn the_rereview_rule_tags_fixed_findings() {
    let prompt = direct_prompt(2, &ReviewerExtra::default());
    assert!(
        prompt.contains("A finding that is fixed is tagged `[fixed]` and keeps no other tag."),
        "{prompt}"
    );
}

#[test]
fn the_rereview_rule_keeps_the_tag_of_an_unfixed_finding() {
    let prompt = direct_prompt(2, &ReviewerExtra::default());
    assert!(
        prompt.contains(
            "A finding that is not fixed keeps its original `[blocker]` or `[minor]` tag."
        ),
        "{prompt}"
    );
}

#[test]
fn the_rereview_prompt_names_the_builder_reply_when_it_exists() {
    let with = direct_prompt_with(
        2,
        &ReviewerExtra::default(),
        &["review-code-r1.md", "builder-r2.md"],
    );
    assert!(with.contains("builder-r2.md"), "{with}");
    assert!(with.contains("builder's reply to those findings"), "{with}");
    let without = direct_prompt(2, &ReviewerExtra::default());
    assert!(!without.contains("builder-r2.md"), "{without}");
}

fn ledger_of(fx: &Fixture) -> String {
    std::fs::read_to_string(fx.job_dir.join("progress.md")).unwrap_or_default()
}

const TWO_BLOCKERS: &str =
    "1. [blocker] src/a.rs:3 bad\n2. [blocker] src/b.rs:9 worse\nVERDICT: CHANGES";

#[test]
fn review_writes_last_review_and_a_counted_ledger_line() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["src-tauri/src/lib.rs"]);
    let rr = reviewer(TWO_BLOCKERS);
    fx.engine(&rr).review_stage().expect("review");
    let last = fx.job().last_review.expect("last_review");
    assert_eq!(last.round, 1);
    assert_eq!(last.verdict, "changes");
    assert_eq!(last.blockers, 2);
    assert_eq!(last.file, "review-code-r1.md");
    assert_eq!(last.source, "build");
    let ledger = ledger_of(&fx);
    assert!(
        ledger.contains("review round 1 (build) verdict Changes, 2 blockers"),
        "{ledger}"
    );
}

#[test]
fn last_review_survives_a_fix_round() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["src-tauri/src/lib.rs"]);
    let rr = reviewer(TWO_BLOCKERS);
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    e.apply_decision(&out).expect("apply");
    assert_eq!(code_review_state(&fx), factory_core::ReviewState::Pending);
    assert_eq!(
        fx.job().last_review.expect("last_review").verdict,
        "changes"
    );
}

#[test]
fn risky_changes_starts_a_fix_round() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["src-tauri/src/lib.rs"]);
    let rr = reviewer(TWO_BLOCKERS);
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    assert_eq!(out.decision, Decision::FixRound);
    assert_eq!(
        e.apply_decision(&out).expect("apply"),
        StageOutcome::Advanced(Stage::Build)
    );
    assert!(fx.job_dir.join("changes-r2.md").exists());
    assert_eq!(fx.job().stage, Stage::Build);
}

#[test]
fn risky_approve_with_failing_final_checks_starts_a_fix_round() {
    let mut fx = Fixture::new();
    build_and_pass_checks(&fx, &["src-tauri/src/lib.rs"]);
    let rr = reviewer("fine\nVERDICT: APPROVE");
    let out = fx.engine(&rr).review_stage().expect("review");
    assert!(matches!(out.decision, Decision::NeedsHuman { .. }));
    fx.config.checks = failing_check();
    assert_eq!(
        fx.engine(&rr).apply_decision(&out).expect("apply"),
        StageOutcome::Advanced(Stage::Build)
    );
    assert_eq!(fx.job().round, 2);
}

#[test]
fn decide_event_carries_verdict_and_risky() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["src-tauri/src/lib.rs"]);
    let rr = reviewer(TWO_BLOCKERS);
    let (_, lines) = factory_telemetry::capture("info", || {
        fx.engine(&rr).review_stage().expect("review");
    });
    let found = lines
        .iter()
        .find(|l| l["event"] == "decide")
        .unwrap_or_else(|| panic!("no decide event in {lines:?}"));
    assert_eq!(found["verdict"], "changes");
    assert_eq!(found["risky"], true);
}

fn run_risky_build_with_failing_check(fx: &Fixture) -> StageOutcome {
    let effects: Vec<Effect> = vec![Box::new(|spec| {
        std::fs::create_dir_all(spec.cwd.join("src-tauri/src")).expect("mkdir");
        std::fs::write(spec.cwd.join("src-tauri/src/lib.rs"), "x\n").expect("write");
        "done".to_string()
    })];
    let runner = scripted(effects);
    fx.engine(&runner).build_stage().expect("build");
    fx.engine(&runner).checks_stage().expect("checks")
}

fn failing_check() -> Vec<factory_core::CheckRule> {
    vec![factory_core::CheckRule {
        paths: vec!["**".into()],
        commands: vec!["false".into()],
        ..factory_core::CheckRule::default()
    }]
}

#[test]
fn risky_failing_checks_with_zero_rounds_park_at_once() {
    let mut fx = Fixture::new();
    fx.config.checks = failing_check();
    fx.config.risky_fix_rounds = Some(0);
    assert!(matches!(
        run_risky_build_with_failing_check(&fx),
        StageOutcome::NeedsHuman(_)
    ));
    let rec = factory_core::ParkRecord::read(&fx.job_dir).expect("park.json");
    assert_eq!(rec.kind, factory_core::ParkKind::ChecksFailed);
    let parked_round = fx.job().round;
    assert!(!fx.job_dir.join("changes-r2.md").exists());
    assert!(!fx
        .job_dir
        .join(format!("changes-r{}.md", parked_round + 1))
        .exists());
    let mut control = Fixture::new();
    control.config.checks = failing_check();
    assert_eq!(
        run_risky_build_with_failing_check(&control),
        StageOutcome::Advanced(Stage::Build)
    );
    assert!(control.job_dir.join("changes-r2.md").exists());
}

fn titles(rec: &factory_core::ParkRecord) -> Vec<&str> {
    rec.parts.iter().map(|p| p.title.as_str()).collect()
}

/// Plays a fix round: the builder writes `files`, then checks and the review run with `reply`.
fn second_round(
    fx: &Fixture,
    files: &'static [&'static str],
    reply: &'static str,
) -> factory_engine::ReviewOutcome {
    let builder: Effect = Box::new(move |spec| {
        for f in files {
            if let Some(parent) = std::path::Path::new(f).parent() {
                std::fs::create_dir_all(spec.cwd.join(parent)).expect("mkdir");
            }
            std::fs::write(spec.cwd.join(f), "y\n").expect("write");
        }
        "done".to_string()
    });
    let runner = scripted(vec![builder, Box::new(move |_| reply.to_string())]);
    fx.engine(&runner).build_stage().expect("build r2");
    fx.engine(&runner).checks_stage().expect("checks r2");
    fx.engine(&runner).review_stage().expect("review r2")
}

#[test]
fn risky_park_evidence_starts_with_the_review() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["src-tauri/src/lib.rs"]);
    let rr = reviewer("fine\nVERDICT: APPROVE");
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    e.apply_decision(&out).expect("apply");
    let rec = factory_core::ParkRecord::read(&fx.job_dir).expect("park.json");
    assert_eq!(
        titles(&rec),
        vec!["Review", "Risk", "Rounds", "Changed files"]
    );
    assert!(
        rec.parts[0].text.starts_with("verdict approve, round 1"),
        "{}",
        rec.parts[0].text
    );
    assert_eq!(rec.parts[2].text, "round 1 (build): approve, 0 blockers");
    assert_eq!(rec.verdict.as_deref(), Some("approve"));
    assert_eq!(rec.risky, Some(true));
    let raw = std::fs::read_to_string(fx.job_dir.join(factory_core::PARK_FILE)).expect("raw");
    let json: serde_json::Value = serde_json::from_str(&raw).expect("json");
    assert_eq!(json["verdict"], "approve");
    assert_eq!(json["risky"], true);
}

#[test]
fn changes_remain_evidence_lists_the_open_blockers() {
    let mut fx = Fixture::new();
    fx.config.fix_rounds = 1;
    build_and_pass_checks(&fx, &["a.txt"]);
    let rr = reviewer(TWO_BLOCKERS);
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    e.apply_decision(&out).expect("apply");
    let out = second_round(
        &fx,
        &["b.txt"],
        "1. [blocker][fixed] src/a.rs:3 bad\n2. [blocker] src/b.rs:9 worse\nVERDICT: CHANGES",
    );
    let rr2 = reviewer("unused");
    fx.engine(&rr2).apply_decision(&out).expect("apply r2");
    let rec = factory_core::ParkRecord::read(&fx.job_dir).expect("park.json");
    assert_eq!(rec.kind, factory_core::ParkKind::ChangesRemain);
    assert_eq!(rec.parts[0].title, "Review");
    let text = &rec.parts[0].text;
    assert!(text.contains("[blocker] src/b.rs:9 worse"), "{text}");
    assert!(!text.contains("[fixed]"), "{text}");
    assert!(!text.contains("src/a.rs:3"), "{text}");
}

#[test]
fn risk_part_names_paths_added_by_fix_rounds() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["src-tauri/a.rs"]);
    let rr = reviewer(TWO_BLOCKERS);
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    e.apply_decision(&out).expect("apply");
    let out = second_round(&fx, &["src-tauri/b.rs"], "fine\nVERDICT: APPROVE");
    let rr2 = reviewer("unused");
    fx.engine(&rr2).apply_decision(&out).expect("apply r2");
    let rec = factory_core::ParkRecord::read(&fx.job_dir).expect("park.json");
    let risk = rec.parts.iter().find(|p| p.title == "Risk").expect("risk");
    assert!(
        risk.text.contains("added by fix rounds: src-tauri/b.rs"),
        "{}",
        risk.text
    );
    assert!(!risk.text.contains("added by fix rounds: src-tauri/a.rs"));
}

#[test]
fn review_part_without_the_file_names_the_verdict() {
    let mut fx = Fixture::new();
    fx.config.fix_rounds = 0;
    build_and_pass_checks(&fx, &["a.txt"]);
    let rr = reviewer(TWO_BLOCKERS);
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    std::fs::remove_file(fx.job_dir.join("review-code-r1.md")).expect("rm");
    e.apply_decision(&out).expect("apply");
    let rec = factory_core::ParkRecord::read(&fx.job_dir).expect("park.json");
    assert_eq!(rec.parts[0].title, "Review");
    assert_eq!(rec.parts[0].text, "verdict changes, findings file missing");
}

#[test]
fn review_part_reads_the_file_inside_the_job_folder() {
    let mut fx = Fixture::new();
    fx.config.fix_rounds = 0;
    build_and_pass_checks(&fx, &["a.txt"]);
    let rr = reviewer(TWO_BLOCKERS);
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    // A stored path with folders must still resolve to the file in the job folder.
    let mut board = factory_core::Board::load(&fx.board_path).expect("load");
    board
        .find_mut("001")
        .expect("job")
        .last_review
        .as_mut()
        .expect("last_review")
        .file = "../x/review-code-r1.md".into();
    board.save(&fx.board_path).expect("save");
    e.apply_decision(&out).expect("apply");
    let rec = factory_core::ParkRecord::read(&fx.job_dir).expect("park.json");
    assert_eq!(rec.parts[0].title, "Review");
    let text = &rec.parts[0].text;
    assert!(text.contains("[blocker]"), "{text}");
    assert!(!text.contains("findings file missing"), "{text}");
}

#[test]
fn nothing_changed_after_a_review_fix_shows_the_review() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let rr = reviewer(TWO_BLOCKERS);
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    e.apply_decision(&out).expect("apply");
    // Only a branch with no commits above the base parks; one with commits goes to review.
    fx.reset_branch_to_base();
    let silent: Effect = Box::new(|_| "no change needed".to_string());
    let rr2 = scripted(vec![silent]);
    assert!(matches!(
        fx.engine(&rr2).build_stage().expect("build r2"),
        StageOutcome::NeedsHuman(_)
    ));
    let rec = factory_core::ParkRecord::read(&fx.job_dir).expect("park.json");
    assert_eq!(rec.kind, factory_core::ParkKind::NothingChanged);
    assert_eq!(rec.parts[0].title, "Review");
    assert!(
        rec.parts[0].text.starts_with("verdict changes, round 1"),
        "{}",
        rec.parts[0].text
    );
}

#[test]
fn risky_final_check_park_keeps_the_risk_part() {
    let mut fx = Fixture::new();
    fx.config.risky_fix_rounds = Some(0);
    build_and_pass_checks(&fx, &["src-tauri/src/lib.rs"]);
    let rr = reviewer("fine\nVERDICT: APPROVE");
    let out = fx.engine(&rr).review_stage().expect("review");
    fx.config.checks = failing_check();
    assert!(matches!(
        fx.engine(&rr).apply_decision(&out).expect("apply"),
        StageOutcome::NeedsHuman(_)
    ));
    let rec = factory_core::ParkRecord::read(&fx.job_dir).expect("park.json");
    assert_eq!(rec.kind, factory_core::ParkKind::ChecksFailed);
    assert_eq!(titles(&rec), vec!["Review", "Risk", "Failing checks"]);
    let last = rec.parts.last().expect("last part");
    assert_eq!(last.source, "checks");
    assert!(!last.text.is_empty());
    assert_eq!(rec.risky, Some(true));
}

#[test]
fn a_round_two_gate_park_shows_the_round_one_review() {
    let mut fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let rr = reviewer(TWO_BLOCKERS);
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    e.apply_decision(&out).expect("apply");
    fx.config.checks = vec![factory_core::CheckRule {
        paths: vec!["src/**".into()],
        commands: vec!["false".into()],
        ..factory_core::CheckRule::default()
    }];
    let builder: Effect = Box::new(|spec| {
        std::fs::write(spec.cwd.join("b.txt"), "y\n").expect("write");
        "done".to_string()
    });
    let runner = scripted(vec![builder]);
    fx.engine(&runner).build_stage().expect("build r2");
    assert!(matches!(
        fx.engine(&runner).checks_stage().expect("checks r2"),
        StageOutcome::NeedsHuman(_)
    ));
    let rec = factory_core::ParkRecord::read(&fx.job_dir).expect("park.json");
    assert_eq!(rec.kind, factory_core::ParkKind::NoChecks);
    assert_eq!(fx.job().round, 2);
    assert_eq!(titles(&rec), ["Review", "Checks", "Why it stopped"]);
    assert!(
        rec.parts[0].text.starts_with("verdict changes, round 1"),
        "{}",
        rec.parts[0].text
    );
}

/// A reviewer run that ends `reason` once, over a fixture that built and passed its checks.
fn failed_review(reason: StopReason) -> (Fixture, StageOutcome, u32) {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let inner = Arc::new(reviewer("fine\nVERDICT: APPROVE"));
    let failing = RoleFailing::new("reviewer", reason, 1, inner.clone());
    let e = fx.engine(&failing);
    let before = fx.job().round;
    let out = e.review_stage().expect("review");
    assert_eq!(fx.job().round, before);
    assert_eq!(out.resume, Some(ResumeAt::Review));
    let parked = e.apply_decision(&out).expect("apply");
    (fx, parked, before)
}

fn assert_parked_review_failed(fx: &Fixture, parked: &StageOutcome, before: u32) {
    assert!(matches!(parked, StageOutcome::NeedsHuman(_)), "{parked:?}");
    let job = fx.job();
    assert_eq!(job.stage, Stage::NeedsHuman);
    assert_eq!(job.park_kind.as_deref(), Some("review-failed"));
    assert_eq!(job.park_resume, Some(ResumeAt::Review));
    assert_eq!(
        job.reviews.get("code"),
        Some(&factory_core::ReviewState::Failed)
    );
    assert!(job.review_missing());
    // The round is the one the review ran in, so no fix round started.
    let reviewed = job.last_review.as_ref().expect("last review").round;
    assert_eq!(job.round, before);
    assert!(!fx
        .job_dir
        .join(format!("changes-r{}.md", reviewed + 1))
        .exists());
    let rec = factory_core::ParkRecord::read(&fx.job_dir).expect("park.json");
    assert!(
        rec.parts.iter().any(|p| p.text.contains("Invalid API key")),
        "{:?}",
        rec.parts
    );
    let summary = job.park_summary.expect("summary");
    assert!(summary.starts_with("review failed"), "{summary}");
}

#[test]
fn a_failed_reviewer_parks_as_review_failed() {
    let (fx, parked, before) = failed_review(StopReason::Failed);
    assert_parked_review_failed(&fx, &parked, before);
}

#[test]
fn a_stalled_reviewer_parks_as_review_failed() {
    let (fx, parked, before) = failed_review(StopReason::Stalled);
    assert_parked_review_failed(&fx, &parked, before);
}

/// Ends every reviewer run `Failed` but keeps the reply text, as a Codex run can.
struct FailedWithText(&'static str);

impl factory_agent::AgentRunner for FailedWithText {
    fn run(&self, _spec: &factory_agent::AgentSpec) -> factory_agent::AgentRun {
        factory_agent::AgentRun {
            stop_reason: StopReason::Failed,
            error: Some("exit after result".into()),
            ..factory_agent::AgentRun::done(self.0)
        }
    }
}

#[test]
fn a_failed_run_with_a_verdict_is_not_review_failed() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let e = fx.engine(&FailedWithText("fine\nVERDICT: APPROVE"));
    let out = e.review_stage().expect("review");
    assert_eq!(out.verdict, Verdict::Approve);
    assert_eq!(out.resume, None);
    assert_eq!(out.decision, Decision::AutoMerge);
    let last = fx.job().last_review.expect("last review");
    assert_eq!(last.verdict, "approve");
}

#[test]
fn a_turn_limit_review_is_not_review_failed() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let inner = Arc::new(reviewer("fine\nVERDICT: APPROVE"));
    let failing = RoleFailing::new("reviewer", StopReason::TurnLimit, 1, inner);
    let e = fx.engine(&failing);
    let out = e.review_stage().expect("review");
    assert_eq!(out.decision, Decision::FixRound);
    assert_eq!(out.resume, None);
    assert_eq!(
        e.apply_decision(&out).expect("apply"),
        StageOutcome::Advanced(Stage::Build)
    );
    assert_eq!(fx.job().round, 2);
}

#[test]
fn a_real_changes_verdict_still_starts_a_fix_round() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let rr = reviewer("1. [blocker] src/a.rs:3 bad\nVERDICT: CHANGES");
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    assert_eq!(out.decision, Decision::FixRound);
    assert_eq!(out.resume, None);
    assert_eq!(fx.job().park_kind, None);
}

/// Counts every check run in a file outside the worktree. Call it before `build_and_pass_checks`.
fn counting_config(fx: &mut Fixture) -> std::path::PathBuf {
    let count = fx.job_dir.join("runs.txt");
    let script = fx.job_dir.join("count.sh");
    std::fs::write(&script, format!("echo run >> {}\n", count.display())).expect("script");
    fx.config.checks = vec![factory_core::CheckRule {
        paths: vec!["**".into()],
        commands: vec![format!("sh {}", script.display())],
        ..factory_core::CheckRule::default()
    }];
    count
}

fn runs(count: &std::path::Path) -> usize {
    std::fs::read_to_string(count)
        .unwrap_or_default()
        .lines()
        .count()
}

/// Reviews `APPROVE` and applies the decision.
fn approve_and_apply(fx: &Fixture) -> StageOutcome {
    let rr = reviewer("fine\nVERDICT: APPROVE");
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    e.apply_decision(&out).expect("apply")
}

#[test]
fn checks_stage_records_the_passing_head_and_commands() {
    let mut fx = Fixture::new();
    counting_config(&mut fx);
    build_and_pass_checks(&fx, &["a.txt"]);
    let job = fx.job();
    assert_eq!(
        job.checks_pass,
        Some(factory_core::ChecksPass {
            head: job.head.clone().expect("head"),
            commands: vec![format!("sh {}", fx.job_dir.join("count.sh").display())],
        })
    );
}

#[test]
fn a_failing_check_run_clears_the_record() {
    let mut fx = Fixture::new();
    counting_config(&mut fx);
    let r = build_and_pass_checks(&fx, &["a.txt"]);
    assert!(fx.job().checks_pass.is_some());
    fx.config.checks[0].commands = vec!["false".into()];
    fx.engine(&r).checks_stage().expect("checks");
    assert_eq!(fx.job().checks_pass, None);
}

#[test]
fn final_gate_reuses_checks_on_an_unchanged_head() {
    let mut fx = Fixture::new();
    let count = counting_config(&mut fx);
    build_and_pass_checks(&fx, &["a.txt"]);
    assert_eq!(
        approve_and_apply(&fx),
        StageOutcome::Advanced(Stage::Approve)
    );
    assert_eq!(runs(&count), 1);
    let ledger = std::fs::read_to_string(fx.job_dir.join("progress.md")).expect("ledger");
    let line = ledger
        .lines()
        .find(|l| l.contains("checks ran: "))
        .expect("a checks ran line");
    assert!(line.contains("(reused from the checks stage)"), "{line}");
}

#[test]
fn final_gate_reruns_checks_when_the_worktree_is_dirty() {
    let mut fx = Fixture::new();
    let count = counting_config(&mut fx);
    build_and_pass_checks(&fx, &["a.txt"]);
    let wt = fx.job().worktree.expect("worktree");
    std::fs::write(std::path::Path::new(&wt).join("stray.txt"), "x").expect("stray");
    assert_eq!(
        approve_and_apply(&fx),
        StageOutcome::Advanced(Stage::Approve)
    );
    assert_eq!(runs(&count), 2);
}

#[test]
fn final_gate_reruns_checks_when_the_head_moved() {
    let mut fx = Fixture::new();
    let count = counting_config(&mut fx);
    build_and_pass_checks(&fx, &["a.txt"]);
    let wt = fx.job().worktree.expect("worktree");
    let head = common::commit_file(std::path::Path::new(&wt), "b.txt", "b");
    factory_engine::BoardStore::new(&fx.board_path, std::time::Duration::from_secs(5))
        .update_job("001", |j| {
            j.head = Some(head);
            Ok(())
        })
        .expect("head");
    assert_eq!(
        approve_and_apply(&fx),
        StageOutcome::Advanced(Stage::Approve)
    );
    assert_eq!(runs(&count), 2);
}

#[test]
fn a_risky_approve_reuses_the_checks_and_parks() {
    let mut fx = Fixture::new();
    let count = counting_config(&mut fx);
    build_and_pass_checks(&fx, &["src-tauri/src/lib.rs"]);
    approve_and_apply(&fx);
    assert_eq!(runs(&count), 1);
    assert_eq!(fx.job().park_kind.as_deref(), Some("risky-diff"));
}

fn diff_name(from: &str, to: &str) -> String {
    format!("review-{}..{}.diff", &from[..7], &to[..7])
}

/// One builder run that writes `file`, then the checks stage.
fn build_checks_round(fx: &Fixture, file: &'static str) -> StageOutcome {
    let builder: Effect = Box::new(move |spec| {
        std::fs::write(spec.cwd.join(file), "z\n").expect("write");
        "done".to_string()
    });
    let runner = scripted(vec![builder]);
    fx.engine(&runner).build_stage().expect("build");
    fx.engine(&runner).checks_stage().expect("checks")
}

/// Reviews the job with `reply` and applies the decision. Returns the reviewer's prompt.
fn review_and_apply(fx: &Fixture, reply: &'static str) -> String {
    let rr = reviewer(reply);
    let e = fx.engine(&rr);
    let out = e.review_stage().expect("review");
    e.apply_decision(&out).expect("apply");
    rr.last_spec_for("reviewer").expect("spec").prompt
}

fn head_of(fx: &Fixture) -> String {
    fx.job().head.expect("head")
}

fn base_of(fx: &Fixture) -> String {
    fx.job().base.expect("base")
}

fn passing_check() -> Vec<factory_core::CheckRule> {
    Fixture::new().config.checks
}

fn names_of(fx: &Fixture, diff: &str) -> String {
    std::fs::read_to_string(fx.job_dir.join(diff.replace(".diff", ".names"))).expect("names")
}

#[test]
fn a_round_with_failed_checks_is_reviewed_later() {
    let mut fx = Fixture::new();
    fx.config.checks = failing_check();
    assert_eq!(
        build_checks_round(&fx, "a.txt"),
        StageOutcome::Advanced(Stage::Build)
    );
    fx.config.checks = passing_check();
    build_checks_round(&fx, "b.txt");
    let head = head_of(&fx);
    let prompt = review_and_apply(&fx, "ok\nVERDICT: APPROVE");
    let name = diff_name(&base_of(&fx), &head);
    assert!(prompt.contains(&name), "{prompt}");
    let names = names_of(&fx, &name);
    assert!(
        names.contains("a.txt") && names.contains("b.txt"),
        "{names}"
    );
}

#[test]
fn a_fix_after_a_review_is_reviewed_alone() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let h1 = head_of(&fx);
    review_and_apply(&fx, TWO_BLOCKERS);
    assert_eq!(fx.job().reviewed_head.as_deref(), Some(h1.as_str()));
    build_checks_round(&fx, "b.txt");
    let h2 = head_of(&fx);
    let prompt = review_and_apply(&fx, "ok\nVERDICT: APPROVE");
    assert!(prompt.contains(&diff_name(&h1, &h2)), "{prompt}");
    assert_eq!(fx.job().reviewed_head.as_deref(), Some(h2.as_str()));
}

#[test]
fn two_failed_rounds_after_a_review_are_both_reviewed() {
    let mut fx = Fixture::new();
    fx.config.fix_rounds = 4;
    build_and_pass_checks(&fx, &["a.txt"]);
    let h1 = head_of(&fx);
    review_and_apply(&fx, TWO_BLOCKERS);
    fx.config.checks = failing_check();
    build_checks_round(&fx, "b.txt");
    build_checks_round(&fx, "c.txt");
    fx.config.checks = passing_check();
    build_checks_round(&fx, "d.txt");
    let h4 = head_of(&fx);
    let prompt = review_and_apply(&fx, "ok\nVERDICT: APPROVE");
    let name = diff_name(&h1, &h4);
    assert!(prompt.contains(&name), "{prompt}");
    let names = names_of(&fx, &name);
    for f in ["b.txt", "c.txt", "d.txt"] {
        assert!(names.contains(f), "{names}");
    }
    assert!(!names.contains("a.txt"), "{names}");
}

#[test]
fn the_ledger_names_the_review_range() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let h1 = head_of(&fx);
    review_and_apply(&fx, TWO_BLOCKERS);
    build_checks_round(&fx, "b.txt");
    let h2 = head_of(&fx);
    review_and_apply(&fx, "ok\nVERDICT: APPROVE");
    let ledger = ledger_of(&fx);
    let range = format!("Ruling: review range round 2: {}..{}", &h1[..7], &h2[..7]);
    assert!(ledger.lines().any(|l| l == range), "{ledger}");
    assert!(
        ledger
            .lines()
            .any(|l| l == "Ruling: review round 2 (review) verdict Approve, 0 blockers"),
        "{ledger}"
    );
}

#[test]
fn a_wider_review_asks_for_every_change() {
    let mut fx = Fixture::new();
    fx.config.fix_rounds = 4;
    build_and_pass_checks(&fx, &["a.txt"]);
    review_and_apply(&fx, TWO_BLOCKERS);
    fx.config.checks = failing_check();
    build_checks_round(&fx, "b.txt");
    fx.config.checks = passing_check();
    build_checks_round(&fx, "c.txt");
    let prompt = review_and_apply(&fx, "ok\nVERDICT: APPROVE");
    assert!(
        prompt.starts_with("Review the changes since the last review for the job."),
        "{prompt}"
    );
    assert!(
        prompt.contains(
            "The diff holds every change since the last review, not only the last fix. Inspect all of it."
        ),
        "{prompt}"
    );
    assert!(!prompt.contains("Inspect the fix diff only."), "{prompt}");
}

#[test]
fn a_plain_fix_review_keeps_its_prompt() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    review_and_apply(&fx, TWO_BLOCKERS);
    build_checks_round(&fx, "b.txt");
    let prompt = review_and_apply(&fx, "ok\nVERDICT: APPROVE");
    assert!(
        prompt.starts_with("Review this round's diff for the job."),
        "{prompt}"
    );
    assert!(prompt.contains("Inspect the fix diff only."), "{prompt}");
}

#[test]
fn a_review_without_a_verdict_is_covered_again() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    review_and_apply(&fx, "I could not decide");
    assert_eq!(fx.job().reviewed_head, None);
    build_checks_round(&fx, "b.txt");
    let head = head_of(&fx);
    let prompt = review_and_apply(&fx, "ok\nVERDICT: APPROVE");
    assert!(
        prompt.contains(&diff_name(&base_of(&fx), &head)),
        "{prompt}"
    );
}

/// Plays a CHANGES review and a second round, sets the board field to `reviewed` and reviews again.
/// Returns the head and the reviewer's prompt of that last review.
fn second_review_with_reviewed_head(fx: &Fixture, reviewed: Option<String>) -> (String, String) {
    build_and_pass_checks(fx, &["a.txt"]);
    review_and_apply(fx, TWO_BLOCKERS);
    build_checks_round(fx, "b.txt");
    factory_engine::BoardStore::new(&fx.board_path, std::time::Duration::from_secs(5))
        .update_job("001", |j| {
            j.reviewed_head = reviewed;
            Ok(())
        })
        .expect("set reviewed head");
    let head = head_of(fx);
    (head, review_and_apply(fx, "ok\nVERDICT: APPROVE"))
}

#[test]
fn a_job_without_the_field_is_reviewed_whole() {
    let fx = Fixture::new();
    let (head, prompt) = second_review_with_reviewed_head(&fx, None);
    assert!(fx.job().prev_head.is_some());
    assert!(
        prompt.contains(&diff_name(&base_of(&fx), &head)),
        "{prompt}"
    );
}

#[test]
fn an_unknown_reviewed_head_reviews_the_whole_job() {
    let fx = Fixture::new();
    let (head, prompt) = second_review_with_reviewed_head(&fx, Some("0".repeat(40)));
    assert!(
        prompt.contains(&diff_name(&base_of(&fx), &head)),
        "{prompt}"
    );
}

#[test]
fn a_second_review_of_one_head_is_whole() {
    let fx = Fixture::new();
    build_and_pass_checks(&fx, &["a.txt"]);
    let name = diff_name(&base_of(&fx), &head_of(&fx));
    for _ in 0..2 {
        let rr = reviewer(TWO_BLOCKERS);
        fx.engine(&rr).review_stage().expect("review");
        let prompt = rr.last_spec_for("reviewer").expect("spec").prompt;
        assert!(prompt.contains(&name), "{prompt}");
    }
    assert_eq!(fx.job().reviewed_head, Some(head_of(&fx)));
}
