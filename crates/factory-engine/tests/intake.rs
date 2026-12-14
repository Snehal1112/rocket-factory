mod common;

use std::path::Path;
use std::sync::{Arc, Mutex};

use common::intake::{
    drafted, one_plan, one_plan_with_follow_ups, plan, two_plans, two_plans_with_follow_ups,
    DrafterReply, IntakeRunner, Script, GOOD_SPEC,
};
use factory_agent::{AgentRun, StopReason};
use factory_core::{AgentFile, Config, Stage};
use factory_engine::{
    create_job, run_intake, run_series, Driver, EngineError, GithubSource, IntakeOutcome,
    IntakeReport, IssueInfo, LabelEvent, Picked, Skip, SkipReason, WorkItem, WorkKey, WorkSource,
    STATE_DONE, STATE_NEEDS_HUMAN, STATE_RUNNING,
};

struct Intake {
    _tmp: tempfile::TempDir,
    main: std::path::PathBuf,
    driver: factory_engine::Driver,
    tracker: common::FakeTracker,
    script: Arc<Script>,
}

fn issue(number: u32) -> IssueInfo {
    IssueInfo {
        number,
        title: format!("Fix thing {number}"),
        body: "The thing is broken.".to_string(),
        labels: vec!["factory".to_string()],
        created_at: "2026-11-01T00:00:00Z".to_string(),
        updated_at: "2026-11-01T00:00:00Z".to_string(),
    }
}

fn config() -> Config {
    Config {
        intake: true,
        intake_trusted: vec!["alice".to_string()],
        ..Config::default()
    }
}

fn setup_with(
    config: Config,
    issues: Vec<IssueInfo>,
    draft: impl Fn(&Path) + Send + Sync + 'static,
    review: &str,
) -> Intake {
    setup_full(
        config,
        issues,
        draft,
        review,
        "fine\nVERDICT: APPROVE",
        drafted,
    )
}

/// `verdict` is what the code reviewers answer, `drafter_reply` the run the drafter returns.
fn setup_full(
    config: Config,
    issues: Vec<IssueInfo>,
    draft: impl Fn(&Path) + Send + Sync + 'static,
    review: &str,
    verdict: &str,
    drafter_reply: fn() -> AgentRun,
) -> Intake {
    setup_inner(config, issues, draft, review, verdict, drafter_reply, None)
}

/// Like `setup_full` with the two-plan draft, and every reviewer of `job` answers with a blocker.
fn setup_changes_for(job: &'static str, config: Config) -> Intake {
    setup_inner(
        config,
        vec![issue(7)],
        two_plans,
        "fine\nVERDICT: APPROVE",
        "fine\nVERDICT: APPROVE",
        drafted,
        Some(job),
    )
}

fn setup_inner(
    config: Config,
    issues: Vec<IssueInfo>,
    draft: impl Fn(&Path) + Send + Sync + 'static,
    review: &str,
    verdict: &str,
    drafter_reply: fn() -> AgentRun,
    changes_for: Option<&'static str>,
) -> Intake {
    let script = Arc::new(Script {
        draft: Box::new(draft),
        review: review.to_string(),
        drafter_reply,
        drafter_specs: Mutex::new(Vec::new()),
        changes_for,
    });
    let wrapped = script.clone();
    let fx = common::SeriesFixture::build(verdict, config, move |inner| {
        Arc::new(IntakeRunner {
            inner,
            script: wrapped.clone(),
        })
    });
    let tracker = common::FakeTracker::new("o/r")
        .with_issues(issues)
        .with_label_actor(7, "factory", "alice");
    let common::SeriesFixture { tmp, main, driver } = fx;
    Intake {
        _tmp: tmp,
        main,
        driver: driver.with_tracker(Box::new(tracker.clone())),
        tracker,
        script,
    }
}

fn setup(draft: impl Fn(&Path) + Send + Sync + 'static) -> Intake {
    setup_with(config(), vec![issue(7)], draft, "fine\nVERDICT: APPROVE")
}

fn edits(it: &Intake) -> Vec<(u32, Vec<String>, Vec<String>)> {
    it.tracker.state.lock().expect("lock").label_edits.clone()
}

fn comments(it: &Intake) -> Vec<(u32, String)> {
    it.tracker.state.lock().expect("lock").comments.clone()
}

/// One pass over the GitHub source of `tracker`.
fn github_pass(
    driver: &Driver,
    tracker: &common::FakeTracker,
    dry_run: bool,
) -> Result<IntakeOutcome, EngineError> {
    run_intake(
        driver,
        &GithubSource::new(driver.config(), tracker),
        dry_run,
    )
    .map(|report| report.outcome)
}

fn report(it: &Intake) -> IntakeReport {
    run_intake(
        &it.driver,
        &GithubSource::new(it.driver.config(), &it.tracker),
        false,
    )
    .expect("run_intake")
}

fn pass(it: &Intake) -> IntakeOutcome {
    github_pass(&it.driver, &it.tracker, false).expect("run_intake")
}

fn s(text: &str) -> Vec<String> {
    vec![text.to_string()]
}

/// Like `setup`, with the lease owner `pass-a` on the driver.
fn setup_owned(draft: impl Fn(&Path) + Send + Sync + 'static) -> Intake {
    let mut it = setup(draft);
    it.driver = it.driver.with_lease_owner("pass-a");
    it
}

/// Takes the project lease for another owner, as a second pass or a job would.
fn hold_by(
    state: &Path,
    owner: &str,
) -> Result<factory_engine::LeaseTake, factory_engine::ProjectLeaseError> {
    factory_engine::acquire_project_lease(
        state,
        "001",
        owner,
        600.0,
        factory_engine::now_secs(),
        std::time::Duration::from_secs(5),
    )
}

fn hold_by_other(it: &Intake) {
    hold_by(&it.driver.layout().state_dir, "someone-else").expect("other holds");
}

#[test]
fn a_pass_on_a_busy_project_changes_nothing() {
    let it = setup_owned(one_plan);
    hold_by_other(&it);
    let err = github_pass(&it.driver, &it.tracker, false).expect_err("busy");
    assert!(matches!(err, EngineError::ProjectBusy(_)), "{err}");
    assert!(it.tracker.calls().is_empty(), "{:?}", it.tracker.calls());
    assert!(!it.driver.layout().intake_dir().exists());
    assert!(it.driver.store().load().expect("board").drafts.is_empty());
}

#[test]
fn two_passes_claim_one_issue_once() {
    let second = Arc::new(Mutex::new(None));
    let sink = second.clone();
    let it = setup_owned(move |draft| {
        let state = draft.ancestors().nth(3).expect("state folder");
        *sink.lock().expect("lock") = Some(hold_by(state, "someone-else"));
        one_plan(draft);
    });
    pass(&it);
    let taken = second.lock().expect("lock").take().expect("drafter ran");
    match taken.expect_err("the second pass is refused") {
        factory_engine::ProjectLeaseError::Held { job, .. } => assert_eq!(job, "intake"),
        other => panic!("{other}"),
    }
    let adds = edits(&it)
        .iter()
        .filter(|(_, add, _)| add == &s(STATE_RUNNING))
        .count();
    assert_eq!(adds, 1);
    assert!(!it.driver.layout().project_lease_file().exists());
}

#[test]
fn a_dry_run_works_in_a_busy_project() {
    let it = setup_owned(one_plan);
    hold_by_other(&it);
    assert!(matches!(
        github_pass(&it.driver, &it.tracker, true).expect("dry run"),
        IntakeOutcome::DryRun {
            item: WorkKey::Issue(7),
            ..
        }
    ));
}

#[test]
fn a_failed_pass_releases_the_lease() {
    let it = setup_owned(|draft| std::fs::write(draft.join("refused.md"), "no\n").expect("refuse"));
    pass(&it);
    assert!(!it.driver.layout().project_lease_file().exists());
}

#[test]
fn the_github_calls_of_a_merge_and_a_failure_do_not_change() {
    const GOLDEN: &str = r#"["list_labelled factory", "labelled_by 7 factory", "edited_at 7", "edit_labels 7", "comment 7", "repo_name", "labels_of 7", "create SECRET-TITLE other work", "edit_labels 7", "comment 7", "close 7"]
[(7, ["factory: running"], ["factory"]), (7, ["factory: done"], ["factory: running"])]
[(7, "factory picked this up as job 001"), (7, "merged as job 001\nfollow-ups filed as #201")]
[(7, ["factory: running"], ["factory"]), (7, ["factory: needs-human"], ["factory: running"])]
["7 factory: needs-human\nreason: draft-refused\nThe drafter would not build this unattended.\nDetails are on the factory machine: run factory status."]"#;
    let merged = setup(one_plan_with_follow_ups);
    pass(&merged);
    let failed = setup(|draft| std::fs::write(draft.join("refused.md"), "no\n").expect("refused"));
    pass(&failed);
    let said: Vec<String> = comments(&failed)
        .iter()
        .map(|(n, text)| format!("{n} {text}"))
        .collect();
    let actual = format!(
        "{:?}\n{:?}\n{:?}\n{:?}\n{:?}",
        merged.tracker.calls(),
        edits(&merged),
        comments(&merged),
        edits(&failed),
        said
    );
    assert_eq!(actual, GOLDEN, "actual:\n{actual}");
}

#[test]
fn a_multi_plan_series_names_the_unmerged_job_in_the_failure_comment() {
    // No fix rounds, so the first changes verdict on job 002 parks it.
    let cfg = Config {
        fix_rounds: 0,
        ..config()
    };
    let it = setup_changes_for("002", cfg);
    assert_eq!(
        pass(&it),
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "build-failed".to_string()
        }
    );
    let board = it.driver.store().load().expect("board");
    let first = board.find("001").expect("job 001");
    assert_eq!(first.stage, Stage::Merged);
    let said = comments(&it);
    assert_eq!(said[0].1, "factory picked this up as job 001, 002");
    let last = &said.last().expect("comment").1;
    assert!(last.contains("reason: build-failed"), "{last}");
    assert!(last.contains("job: 002"), "{last}");
    assert!(!last.contains("job: 001"), "{last}");
}

#[test]
fn an_off_config_does_nothing() {
    let it = setup_with(Config::default(), vec![issue(7)], one_plan, "x");
    assert_eq!(pass(&it), IntakeOutcome::Off);
    assert!(it.tracker.calls().is_empty());
}

#[test]
fn a_pass_with_no_eligible_issue_changes_nothing() {
    let it = setup_with(config(), Vec::new(), one_plan, "x");
    assert_eq!(pass(&it), IntakeOutcome::NoIssue);
    assert_eq!(it.tracker.count("edit_labels"), 0);
    assert!(it.script.drafter_specs.lock().expect("specs").is_empty());
}

#[test]
fn a_dry_run_changes_no_label_and_runs_no_agent() {
    let it = setup(one_plan);
    let out = github_pass(&it.driver, &it.tracker, true).expect("dry run");
    assert!(
        matches!(
            out,
            IntakeOutcome::DryRun {
                item: WorkKey::Issue(7),
                ..
            }
        ),
        "{out:?}"
    );
    assert_eq!(it.tracker.count("edit_labels"), 0);
    assert_eq!(it.tracker.count("comment"), 0);
    assert!(it.script.drafter_specs.lock().expect("specs").is_empty());
}

#[test]
fn a_tracker_failure_before_the_claim_leaves_the_labels_alone() {
    for method in ["list_labelled", "current_user"] {
        // An empty trusted list makes the pass ask for the gh user.
        let cfg = Config {
            intake: true,
            ..Config::default()
        };
        let it = setup_with(cfg, vec![issue(7)], one_plan, "x");
        it.tracker.fail_on(method);
        let err = github_pass(&it.driver, &it.tracker, false).expect_err(method);
        assert!(err.to_string().contains("intake"), "{method}: {err}");
        assert_eq!(it.tracker.count("edit_labels"), 0, "{method}");
        assert!(it.script.drafter_specs.lock().expect("specs").is_empty());
    }
}

#[test]
fn a_refused_draft_labels_the_issue_needs_human() {
    let it = setup(|draft| {
        std::fs::write(draft.join("refused.md"), "SECRET-MARKER too big").expect("refused");
    });
    let out = pass(&it);
    assert_eq!(
        out,
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "draft-refused".to_string()
        }
    );
    assert_eq!(
        edits(&it),
        vec![
            (7, s(STATE_RUNNING), s("factory")),
            (7, s(STATE_NEEDS_HUMAN), s(STATE_RUNNING)),
        ]
    );
    let said = comments(&it);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].1.contains("draft-refused"), "{}", said[0].1);
    let draft = it.driver.layout().intake_dir().join("7").join("draft");
    assert!(
        !said[0].1.contains(&draft.display().to_string()),
        "{}",
        said[0].1
    );
}

#[test]
fn a_failure_comment_never_contains_agent_text() {
    let it = setup(|draft| {
        std::fs::write(draft.join("refused.md"), "SECRET-MARKER too big").expect("refused");
    });
    pass(&it);
    let intake_dir = it.driver.layout().intake_dir().display().to_string();
    for (_, body) in comments(&it) {
        assert!(!body.contains("SECRET-MARKER"), "{body}");
        assert!(!body.contains(&intake_dir), "{body}");
    }
}

#[test]
fn a_refusal_code_reaches_the_comment() {
    let it = setup(|draft| {
        std::fs::write(
            draft.join("refused.md"),
            "Reason: needs-decision\nSECRET-MARKER\n",
        )
        .expect("refused");
    });
    assert_eq!(
        pass(&it),
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "needs-decision".to_string()
        }
    );
    assert_eq!(
        comments(&it),
        vec![(
            7,
            "factory: needs-human\nreason: needs-decision\n\
             The issue leaves a choice open that a person must make.\n\
             Details are on the factory machine: run factory status."
                .to_string()
        )]
    );
}

#[test]
fn already_built_needs_a_real_file_and_line() {
    let it = setup(|draft| {
        std::fs::write(
            draft.join("refused.md"),
            "Reason: already-built\nFound: README.md:1\nIt exists.\n",
        )
        .expect("refused");
    });
    assert_eq!(
        pass(&it),
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "already-built".to_string()
        }
    );
    let all = comments(&it);
    assert!(
        all[0].1.contains(
            "The drafter found this work on the base branch. Check it, then close the issue."
        ),
        "{all:?}"
    );
    let it = setup(|draft| {
        std::fs::write(
            draft.join("refused.md"),
            "Reason: already-built\nFound: README.md:9999\nIt exists.\n",
        )
        .expect("refused");
    });
    assert_eq!(
        pass(&it),
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "draft-refused".to_string()
        }
    );
}

#[test]
fn a_refusal_without_text_still_settles() {
    for bytes in [&b"\xff\xfe"[..], &b""[..]] {
        let it = setup(move |draft| {
            std::fs::write(draft.join("refused.md"), bytes).expect("refused");
        });
        assert_eq!(
            pass(&it),
            IntakeOutcome::Failed {
                item: WorkKey::Issue(7),
                reason: "draft-refused".to_string()
            }
        );
    }
}

#[test]
fn a_job_creation_io_error_fails_at_once_without_a_redraft() {
    let it = setup(one_plan);
    // A file where the jobs folder belongs makes add_job fail with an I/O error after validation.
    let jobs = it.driver.layout().jobs_dir.clone();
    if jobs.is_dir() {
        std::fs::remove_dir_all(&jobs).expect("remove the jobs folder");
    }
    std::fs::create_dir_all(jobs.parent().expect("jobs parent")).expect("jobs parent");
    std::fs::write(&jobs, "not a folder").expect("jobs file");
    assert_eq!(
        pass(&it),
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "draft-invalid".to_string()
        }
    );
    assert_eq!(it.script.drafter_specs.lock().expect("specs").len(), 1);
    assert!(it.driver.store().load().expect("board").jobs.is_empty());
}

#[test]
fn a_draft_with_a_placeholder_is_redrafted_once() {
    let it = setup(|draft| {
        let spec = GOOD_SPEC.replace("in one step.", "in one step. TBD");
        std::fs::write(draft.join("spec.md"), spec).expect("spec");
        std::fs::write(draft.join("plan-01-a.md"), plan(1, "none")).expect("plan");
    });
    assert_eq!(
        pass(&it),
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "draft-invalid".to_string()
        }
    );
    let calls = it.script.drafter_specs.lock().expect("specs");
    assert_eq!(calls.len(), 2, "one redraft, no more");
    assert!(calls[1].prompt.contains("still has"), "{}", calls[1].prompt);
}

#[test]
fn an_intake_job_has_no_user_decision_warning() {
    let it = setup(one_plan);
    assert!(matches!(pass(&it), IntakeOutcome::Merged { .. }), "merged");
    let board = it.driver.store().load().expect("board");
    assert_eq!(board.jobs.len(), 1);
    if let Some(warning) = &board.jobs[0].spec_warning {
        assert!(!warning.contains("answered by the user"), "{warning}");
    }
}

#[test]
fn an_unsourced_draft_is_redrafted_once_then_fails_spec_review() {
    let it = setup(|draft| {
        let spec = GOOD_SPEC.replace(" Source: README.md:1.", "");
        std::fs::write(draft.join("spec.md"), spec).expect("spec");
        std::fs::write(draft.join("plan-01-a.md"), plan(1, "none")).expect("plan");
    });
    assert_eq!(
        pass(&it),
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "spec-review".to_string()
        }
    );
    let calls = it.script.drafter_specs.lock().expect("specs");
    assert_eq!(calls.len(), 2, "one redraft, no more");
    assert!(
        calls[1].prompt.contains("Use the readme."),
        "{}",
        calls[1].prompt
    );
    assert!(it.driver.store().load().expect("board").jobs.is_empty());
}

#[test]
fn a_risky_draft_with_sourced_decisions_creates_the_job() {
    let config = Config {
        risk_paths: vec!["src-tauri/**".to_string()],
        ..config()
    };
    let it = setup_with(
        config,
        vec![issue(7)],
        |draft| {
            std::fs::write(draft.join("spec.md"), GOOD_SPEC).expect("spec");
            let risky = "# Plan\n\n### Task 1: t\n\n**Files:**\n- Modify: `src-tauri/src/lib.rs`\n\nNext plan: none\n";
            std::fs::write(draft.join("plan-01-a.md"), risky).expect("plan");
        },
        "fine\nVERDICT: APPROVE",
    );
    assert!(matches!(pass(&it), IntakeOutcome::Merged { .. }), "merged");
    assert_eq!(it.driver.store().load().expect("board").jobs.len(), 1);
}

const RISKY_PLAN: &str =
    "# Plan\n\n### Task 1: t\n\n**Files:**\n- Modify: `src-tauri/src/lib.rs`\n\nNext plan: none\n";

fn risky_config() -> Config {
    Config {
        risk_paths: vec!["src-tauri/**".to_string()],
        ..config()
    }
}

/// The spec with its only decision sourced by a quote of the issue body.
fn quoted_spec() -> String {
    GOOD_SPEC.replace(
        "Source: README.md:1.",
        "Source: issue \"The thing is broken.\".",
    )
}

fn draft_of(spec: String, plan: &str) -> impl Fn(&Path) + Send + Sync + 'static {
    let plan = plan.to_string();
    move |draft| {
        std::fs::write(draft.join("spec.md"), &spec).expect("spec");
        std::fs::write(draft.join("plan-01-a.md"), &plan).expect("plan");
    }
}

fn needs_decision_without_job(it: &Intake) {
    assert_eq!(
        pass(it),
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "needs-decision".to_string()
        }
    );
    assert_eq!(it.script.drafter_specs.lock().expect("specs").len(), 1);
    assert!(it.driver.store().load().expect("board").jobs.is_empty());
    assert_eq!(
        comments(it),
        vec![(
            7,
            "factory: needs-human\nreason: needs-decision\n\
             The issue leaves a choice open that a person must make.\n\
             Details are on the factory machine: run factory status."
                .to_string()
        )]
    );
}

#[test]
fn an_issue_only_decision_on_a_risky_path_is_not_redrafted() {
    let it = setup_with(
        risky_config(),
        vec![issue(7)],
        draft_of(quoted_spec(), RISKY_PLAN),
        "fine\nVERDICT: APPROVE",
    );
    needs_decision_without_job(&it);
}

#[test]
fn a_second_issue_only_decision_on_a_risky_path_is_not_redrafted() {
    let spec = GOOD_SPEC.replace(
        "Source: README.md:1. Decided by: call\n",
        "Source: README.md:1. Decided by: call\n\
         - Keep it. Source: issue \"The thing is broken.\". Decided by: call\n",
    );
    assert!(spec.contains("- Keep it."), "{spec}");
    let it = setup_with(
        risky_config(),
        vec![issue(7)],
        draft_of(spec, RISKY_PLAN),
        "fine\nVERDICT: APPROVE",
    );
    needs_decision_without_job(&it);
}

#[test]
fn a_quoted_decision_creates_the_job() {
    let it = setup(draft_of(quoted_spec(), &plan(1, "none")));
    assert!(matches!(pass(&it), IntakeOutcome::Merged { .. }), "merged");
    assert_eq!(it.driver.store().load().expect("board").jobs.len(), 1);
}

#[test]
fn a_draft_without_decisions_creates_the_job() {
    let spec = GOOD_SPEC.replace(
        "\n## Decisions\n\n- Use the readme. Source: README.md:1. Decided by: call\n",
        "",
    );
    assert!(!spec.contains("Decisions"), "{spec}");
    let it = setup(draft_of(spec, &plan(1, "none")));
    assert!(matches!(pass(&it), IntakeOutcome::Merged { .. }), "merged");
    assert_eq!(it.driver.store().load().expect("board").jobs.len(), 1);
}

#[test]
fn no_decisions_on_a_risky_path_stop_the_pass() {
    let spec = GOOD_SPEC.replace(
        "\n## Decisions\n\n- Use the readme. Source: README.md:1. Decided by: call\n",
        "",
    );
    let it = setup_with(
        risky_config(),
        vec![issue(7)],
        draft_of(spec, RISKY_PLAN),
        "fine\nVERDICT: APPROVE",
    );
    needs_decision_without_job(&it);
}

#[test]
fn intake_never_creates_a_job_without_plans() {
    let it = setup(|draft| {
        std::fs::write(draft.join("spec.md"), GOOD_SPEC).expect("spec");
    });
    let out = pass(&it);
    assert_eq!(
        out,
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "draft-invalid".to_string()
        }
    );
    assert!(it.driver.store().load().expect("board").jobs.is_empty());
    assert_eq!(it.script.drafter_specs.lock().expect("specs").len(), 1);
}

#[test]
fn intake_refuses_a_draft_folder_with_bad_characters() {
    let tmp = tempfile::tempdir().expect("tmp");
    let main = tmp.path().join("my repo");
    common::init_repo(&main);
    let runner = Arc::new(common::scripted(Vec::new()));
    let driver = common::driver_for(&main, runner.clone(), config());
    let tracker = common::FakeTracker::new("o/r")
        .with_issues(vec![issue(7)])
        .with_label_actor(7, "factory", "alice");
    let out = github_pass(&driver, &tracker, false).expect("run_intake");
    assert_eq!(
        out,
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "draft-invalid".to_string()
        }
    );
    assert!(runner.last_spec().is_none(), "no agent ran");
}

#[test]
fn a_merged_issue_is_commented_closed_and_labelled_done() {
    let it = setup(one_plan);
    let out = pass(&it);
    assert_eq!(
        out,
        IntakeOutcome::Merged {
            item: WorkKey::Issue(7),
            jobs: vec!["001".to_string()]
        }
    );
    let board = it.driver.store().load().expect("board");
    assert_eq!(board.jobs.len(), 1);
    assert_eq!(board.jobs[0].stage, Stage::Merged);
    assert_eq!(board.jobs[0].issues, vec![7]);
    let said = comments(&it);
    assert_eq!(said[0].1, "factory picked this up as job 001");
    assert_eq!(said[1].1, "merged as job 001\nno follow-ups");
    assert_eq!(it.tracker.state.lock().expect("lock").closes, vec![7]);
    assert_eq!(
        edits(&it).last(),
        Some(&(7, s(STATE_DONE), s(STATE_RUNNING)))
    );
    // The drafter saw the export and the draft folder only.
    let calls = it.script.drafter_specs.lock().expect("specs");
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0].cwd.ends_with("intake/7/tree"),
        "{:?}",
        calls[0].cwd
    );
    assert!(it.main.join("README.md").exists());
}

#[test]
fn a_merged_intake_job_files_its_follow_ups_before_the_close() {
    let it = setup(one_plan_with_follow_ups);
    it.tracker.state.lock().expect("lock").labels.insert(
        7,
        vec!["factory".into(), "priority: P0".into(), "tech-debt".into()],
    );
    assert!(matches!(pass(&it), IntakeOutcome::Merged { .. }));
    let calls = it.tracker.calls();
    let at = |p: &str| calls.iter().position(|c| c.starts_with(p)).expect("call");
    assert!(at("create") < at("close"), "{calls:?}");
    let s = it.tracker.state.lock().expect("lock");
    assert_eq!(s.created.len(), 1);
    assert_eq!(
        s.created[0].2,
        vec!["priority: P0".to_string(), "tech-debt".to_string()]
    );
    assert_eq!(s.closes, vec![7]);
}

#[test]
fn the_intake_comment_names_only_issue_numbers() {
    let it = setup(one_plan_with_follow_ups);
    pass(&it);
    let said = comments(&it);
    assert_eq!(said[1].1, "merged as job 001\nfollow-ups filed as #201");
    assert!(!said[1].1.contains("SECRET-TITLE"));
}

#[test]
fn a_merged_intake_job_without_follow_ups_says_so() {
    let it = setup(one_plan);
    pass(&it);
    assert_eq!(comments(&it)[1].1, "merged as job 001\nno follow-ups");
}

#[test]
fn a_failed_follow_up_still_closes_the_intake_issue_and_says_so() {
    let it = setup(one_plan_with_follow_ups);
    it.tracker.fail_on("create");
    assert!(matches!(pass(&it), IntakeOutcome::Merged { .. }));
    assert_eq!(
        comments(&it)[1].1,
        "merged as job 001\nfollow-ups not filed, see the spec of job 001"
    );
    assert_eq!(it.tracker.state.lock().expect("lock").closes, vec![7]);
    assert_eq!(
        edits(&it).last(),
        Some(&(7, s(STATE_DONE), s(STATE_RUNNING)))
    );
}

#[test]
fn a_failed_follow_up_in_a_two_plan_series_names_the_last_job() {
    let it = setup(two_plans_with_follow_ups);
    it.tracker.fail_on("create");
    assert!(matches!(pass(&it), IntakeOutcome::Merged { .. }));
    assert_eq!(
        comments(&it)[1].1,
        "merged as job 001, 002\nfollow-ups not filed, see the spec of job 002"
    );
    assert_eq!(it.tracker.state.lock().expect("lock").closes, vec![7]);
    assert_eq!(
        edits(&it).last(),
        Some(&(7, s(STATE_DONE), s(STATE_RUNNING)))
    );
}

#[test]
fn a_two_plan_series_files_its_follow_ups_once() {
    let it = setup(two_plans_with_follow_ups);
    pass(&it);
    assert_eq!(it.tracker.state.lock().expect("lock").created.len(), 1);
    assert_eq!(
        comments(&it)[1].1,
        "merged as job 001, 002\nfollow-ups filed as #201"
    );
}

#[test]
fn intake_marks_every_job_of_the_series() {
    let it = setup(two_plans);
    let out = pass(&it);
    assert_eq!(
        out,
        IntakeOutcome::Merged {
            item: WorkKey::Issue(7),
            jobs: vec!["001".to_string(), "002".to_string()]
        }
    );
    let board = it.driver.store().load().expect("board");
    assert_eq!(board.jobs.len(), 2);
    assert!(board.jobs.iter().all(|j| j.intake_issue == Some(7)));
}

#[test]
fn an_issue_number_in_the_title_does_not_name_another_issue() {
    let mut tricky = issue(7);
    tricky.title = "Fix #999 and #1000".to_string();
    let it = setup_with(config(), vec![tricky], one_plan, "x\nVERDICT: APPROVE");
    pass(&it);
    let board = it.driver.store().load().expect("board");
    assert_eq!(board.jobs[0].issues, vec![7]);
}

#[test]
fn a_late_created_plan_job_keeps_the_intake_marker() {
    let fx = common::SeriesFixture::new("fine\nVERDICT: APPROVE");
    let a = fx.plan_file("plan-01-a.md", 1, "plan-02-b.md");
    fx.plan_file("plan-02-b.md", 1, "none");
    let job = create_job(&fx.driver, "late", "two plans", Some(&a), None).expect("create");
    // Make the board look like one written before the plans got their jobs up front.
    fx.driver
        .store()
        .update(|board| {
            board.jobs.truncate(1);
            board.jobs[0].intake_issue = Some(7);
            Ok(())
        })
        .expect("rewrite board");
    run_series(&fx.driver, &job.id).expect("series");
    let board = fx.driver.store().load().expect("board");
    assert_eq!(board.jobs.len(), 2);
    assert_eq!(board.jobs[1].intake_issue, Some(7));
}

#[test]
fn a_late_created_plan_job_keeps_the_card_marker() {
    let fx = common::SeriesFixture::new("fine\nVERDICT: APPROVE");
    let a = fx.plan_file("plan-01-a.md", 1, "plan-02-b.md");
    fx.plan_file("plan-02-b.md", 1, "none");
    let job = create_job(&fx.driver, "late", "two plans", Some(&a), None).expect("create");
    let card = Some("d9824bdc84454327be8b5b47500af6ce".to_string());
    // Make the board look like one written before the plans got their jobs up front.
    fx.driver
        .store()
        .update(|board| {
            board.jobs.truncate(1);
            board.jobs[0].intake_card = card.clone();
            Ok(())
        })
        .expect("rewrite board");
    run_series(&fx.driver, &job.id).expect("series");
    let board = fx.driver.store().load().expect("board");
    assert_eq!(board.jobs.len(), 2);
    assert_eq!(board.jobs[1].intake_card, card);
    assert_eq!(board.jobs[1].intake_issue, None);
}

#[test]
fn a_late_plan_job_is_refused_when_the_card_id_is_unreadable() {
    let fx = common::SeriesFixture::new("fine\nVERDICT: APPROVE");
    let a = fx.plan_file("plan-01-a.md", 1, "plan-02-b.md");
    fx.plan_file("plan-02-b.md", 1, "none");
    let job = create_job(&fx.driver, "late", "two plans", Some(&a), None).expect("create");
    fx.driver
        .store()
        .update(|board| {
            board.jobs.truncate(1);
            board.jobs[0].intake_card = Some("../x".to_string());
            Ok(())
        })
        .expect("rewrite board");
    let err = run_series(&fx.driver, &job.id).expect_err("unreadable marker");
    assert!(err.to_string().contains("intake marker"), "{err}");
    assert_eq!(fx.driver.store().load().expect("board").jobs.len(), 1);
}

#[test]
fn a_job_that_ends_needs_human_labels_the_issue_with_its_job_id() {
    // No fix rounds, so the first changes verdict parks the job.
    let cfg = Config {
        fix_rounds: 0,
        ..config()
    };
    let it = setup_full(
        cfg,
        vec![issue(7)],
        one_plan,
        "fine\nVERDICT: APPROVE",
        "[blocker] REVIEWER-TEXT wrong\nVERDICT: CHANGES",
        drafted,
    );
    let out = pass(&it);
    assert_eq!(
        out,
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "build-failed".to_string()
        }
    );
    assert_eq!(
        edits(&it).last(),
        Some(&(7, s(STATE_NEEDS_HUMAN), s(STATE_RUNNING)))
    );
    let said = comments(&it);
    assert_eq!(said[0].1, "factory picked this up as job 001");
    let last = &said.last().expect("comment").1;
    assert!(last.contains("reason: build-failed"), "{last}");
    assert!(last.contains("job: 001"), "{last}");
    let draft = it.driver.layout().intake_dir().join("7").join("draft");
    assert!(!last.contains(&draft.display().to_string()), "{last}");
    assert!(!last.contains("REVIEWER-TEXT"), "{last}");
    assert_eq!(it.tracker.state.lock().expect("lock").closes.len(), 0);
}

fn over_budget() -> AgentRun {
    AgentRun {
        stop_reason: StopReason::BudgetStop,
        ..AgentRun::done("SECRET-MARKER partial")
    }
}

fn stalled() -> AgentRun {
    AgentRun {
        stop_reason: StopReason::Stalled,
        ..AgentRun::done("SECRET-MARKER partial")
    }
}

fn failed() -> AgentRun {
    AgentRun {
        stop_reason: StopReason::Failed,
        ..AgentRun::done("")
    }
}

fn turn_limit() -> AgentRun {
    AgentRun {
        stop_reason: StopReason::TurnLimit,
        ..AgentRun::done("partial")
    }
}

fn secret() -> AgentRun {
    AgentRun::done("SECRET-MARKER")
}

#[test]
fn a_drafter_that_cannot_start_fails_with_the_drafter_failed_code() {
    for reply in [failed as DrafterReply, stalled] {
        let it = setup_full(
            config(),
            vec![issue(7)],
            |_| {},
            "x",
            "fine\nVERDICT: APPROVE",
            reply,
        );
        assert_eq!(
            pass(&it),
            IntakeOutcome::Failed {
                item: WorkKey::Issue(7),
                reason: "drafter-failed".to_string()
            }
        );
        assert!(it.driver.store().load().expect("board").jobs.is_empty());
        let said = comments(&it);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].1.contains("reason: drafter-failed"),
            "{}",
            said[0].1
        );
    }
}

#[test]
fn a_drafter_that_hits_the_turn_limit_is_draft_invalid() {
    let it = setup_full(
        config(),
        vec![issue(7)],
        |_| {},
        "x",
        "fine\nVERDICT: APPROVE",
        turn_limit,
    );
    assert_eq!(
        pass(&it),
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "draft-invalid".to_string()
        }
    );
}

#[test]
fn an_empty_draft_failure_comment_never_holds_the_last_message() {
    let it = setup_full(
        config(),
        vec![issue(7)],
        |_| {},
        "x",
        "fine\nVERDICT: APPROVE",
        secret,
    );
    assert_eq!(
        pass(&it),
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "draft-invalid".to_string()
        }
    );
    let said = comments(&it);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(!said[0].1.contains("SECRET-MARKER"), "{}", said[0].1);
}

#[test]
fn a_drafter_that_stops_early_fails_the_issue_with_no_job() {
    let cases: [(DrafterReply, &str); 2] =
        [(over_budget, "over-budget"), (stalled, "drafter-failed")];
    for (reply, reason) in cases {
        let it = setup_full(
            config(),
            vec![issue(7)],
            one_plan,
            "x",
            "fine\nVERDICT: APPROVE",
            reply,
        );
        let out = pass(&it);
        assert_eq!(
            out,
            IntakeOutcome::Failed {
                item: WorkKey::Issue(7),
                reason: reason.to_string()
            }
        );
        assert!(it.driver.store().load().expect("board").jobs.is_empty());
        assert_eq!(
            edits(&it).last(),
            Some(&(7, s(STATE_NEEDS_HUMAN), s(STATE_RUNNING)))
        );
        let said = comments(&it);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].1.contains(&format!("reason: {reason}")),
            "{}",
            said[0].1
        );
        assert!(!said[0].1.contains("job:"), "{}", said[0].1);
        assert!(!said[0].1.contains("SECRET-MARKER"), "{}", said[0].1);
    }
}

#[test]
fn a_drafter_run_adds_a_usage_line() {
    let it = setup(one_plan);
    pass(&it);
    let log = std::fs::read_to_string(it.driver.layout().intake_usage_file()).expect("usage log");
    let line: serde_json::Value =
        serde_json::from_str(log.lines().next().expect("line")).expect("json");
    assert_eq!(line["role"], "intake-drafter");
    assert_eq!(line["job"], "intake");
}

/// Gives the driver of `it` agent files with the given names.
fn with_agent_files(it: Intake, names: &[&str]) -> Intake {
    Intake {
        driver: it.driver.with_agent_files(
            names
                .iter()
                .map(|n| AgentFile {
                    name: n.to_string(),
                    content: "x".to_string(),
                })
                .collect(),
        ),
        ..it
    }
}

#[test]
fn intake_refuses_when_the_drafter_agent_file_is_missing() {
    let it = with_agent_files(
        setup_with(config(), vec![issue(7)], one_plan, "x"),
        &["factory-builder.md"],
    );
    for dry_run in [false, true] {
        let err = github_pass(&it.driver, &it.tracker, dry_run).expect_err("missing agent file");
        let text = err.to_string();
        assert!(text.contains("factory presets refresh"), "{text}");
        assert!(text.contains("factory-intake-drafter.md"), "{text}");
        assert_eq!(it.tracker.count("edit_labels"), 0);
        assert_eq!(it.tracker.count("comment"), 0);
        assert!(it.script.drafter_specs.lock().expect("specs").is_empty());
    }
}

#[test]
fn intake_accepts_the_drafter_agent_file_with_or_without_md() {
    for name in ["factory-intake-drafter.md", "factory-intake-drafter"] {
        let it = with_agent_files(setup_with(config(), vec![issue(7)], one_plan, "x"), &[name]);
        let out = github_pass(&it.driver, &it.tracker, true).expect("dry run");
        assert!(matches!(out, IntakeOutcome::DryRun { .. }), "{name}");
    }
}

#[test]
fn intake_does_not_check_the_agent_file_when_the_driver_has_none() {
    let it = setup(one_plan);
    let out = github_pass(&it.driver, &it.tracker, true).expect("dry run");
    assert!(matches!(out, IntakeOutcome::DryRun { .. }));
}

#[test]
fn intake_refuses_to_run_under_codex() {
    let cfg = Config {
        agent_cli: Some("codex".to_string()),
        ..config()
    };
    let it = setup_with(cfg, vec![issue(7)], one_plan, "x");
    let err = github_pass(&it.driver, &it.tracker, false).expect_err("codex");
    assert!(err.to_string().contains("codex"), "{err}");
    assert_eq!(it.tracker.count("edit_labels"), 0);
    assert!(it.script.drafter_specs.lock().expect("specs").is_empty());
}

#[test]
fn an_issue_reference_in_the_title_does_not_reach_the_job_feature() {
    let mut tricky = issue(7);
    tricky.title = "Fixes #999".to_string();
    let it = setup_with(config(), vec![tricky], one_plan, "x\nVERDICT: APPROVE");
    pass(&it);
    let board = it.driver.store().load().expect("board");
    assert!(
        !board.jobs[0].feature.contains("#999"),
        "{}",
        board.jobs[0].feature
    );
}

#[test]
fn a_spec_review_refusal_redrafts_once_then_fails() {
    let it = setup_with(
        config(),
        vec![issue(7)],
        one_plan,
        "FINDING-ONE needs a fix\nVERDICT: CHANGES",
    );
    let out = pass(&it);
    assert_eq!(
        out,
        IntakeOutcome::Failed {
            item: WorkKey::Issue(7),
            reason: "spec-review".to_string()
        }
    );
    let calls = it.script.drafter_specs.lock().expect("specs");
    assert_eq!(calls.len(), 2, "one redraft, no more");
    assert!(!calls[0].prompt.contains("FINDING-ONE"));
    assert!(
        calls[1].prompt.contains("FINDING-ONE"),
        "{}",
        calls[1].prompt
    );
    assert!(it.driver.store().load().expect("board").jobs.is_empty());
    for (_, body) in comments(&it) {
        assert!(!body.contains("FINDING-ONE"), "{body}");
    }
}

fn drafts(it: &Intake) -> Vec<factory_core::Draft> {
    it.driver.store().load().expect("board").drafts
}

fn refuse(draft: &Path) {
    std::fs::write(draft.join("refused.md"), "too big").expect("refused");
}

#[test]
fn the_claim_adds_a_draft_card_while_the_drafter_runs() {
    let seen = Arc::new(Mutex::new(String::new()));
    let capture = seen.clone();
    let it = setup(move |draft| {
        let board = draft.parent().and_then(Path::parent).and_then(Path::parent);
        let file = board.expect("state dir").join("board.json");
        *capture.lock().expect("lock") = std::fs::read_to_string(file).expect("board file");
        one_plan(draft);
    });
    pass(&it);
    let text = seen.lock().expect("lock").clone();
    let board: factory_core::Board = serde_json::from_str(&text).expect("board json");
    assert!(board.jobs.is_empty(), "{text}");
    assert_eq!(board.drafts.len(), 1, "{text}");
    let card = &board.drafts[0];
    assert_eq!(card.slug, "issue-7");
    assert_eq!(card.stage, "drafting-from-issue");
    assert_eq!(card.issue, Some(7));
    assert_eq!(card.feature, "Fix thing 7, #7");
}

#[test]
fn a_merged_issue_leaves_no_draft_card() {
    let it = setup(one_plan);
    pass(&it);
    let board = it.driver.store().load().expect("board");
    assert!(board.drafts.is_empty(), "{:?}", board.drafts);
    assert_eq!(board.jobs.len(), 1);
    assert_eq!(board.jobs[0].intake_issue, Some(7));
}

#[test]
fn a_refused_draft_leaves_a_failed_card_with_the_reason_code() {
    let it = setup(refuse);
    pass(&it);
    let cards = drafts(&it);
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert_eq!(cards[0].slug, "issue-7");
    assert_eq!(cards[0].stage, "draft-failed");
    assert_eq!(cards[0].note.as_deref(), Some("draft-refused"));
    assert_eq!(cards[0].issue, Some(7));
}

fn reason_files(it: &Intake) -> Vec<std::path::PathBuf> {
    let dir = it.driver.layout().intake_reasons_dir("7");
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .expect("reasons dir")
        .map(|e| e.expect("entry").path())
        .collect();
    files.sort();
    files
}

fn refuse_with(text: &'static str) -> impl Fn(&Path) + Send + Sync + 'static {
    move |draft| std::fs::write(draft.join("refused.md"), text).expect("refused")
}

#[test]
fn a_second_pass_keeps_the_first_reason_file() {
    let it = setup(refuse_with("Reason: too-big\nSECRET-ONE\n"));
    pass(&it);
    pass(&it);
    let files = reason_files(&it);
    assert_eq!(files.len(), 2, "{files:?}");
    for file in files {
        let text = std::fs::read_to_string(&file).expect("read");
        for part in ["#7", "too-big", "SECRET-ONE"] {
            assert!(text.contains(part), "{part} in {text}");
        }
    }
}

#[test]
fn the_first_refusal_is_in_the_reason_file() {
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let it = setup(move |draft| {
        if calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            let spec = GOOD_SPEC.replace("in one step.", "in one step. TBD");
            std::fs::write(draft.join("spec.md"), spec).expect("spec");
            std::fs::write(draft.join("plan-01-a.md"), plan(1, "none")).expect("plan");
        } else {
            refuse_with("Reason: unclear\nSECRET-TWO\n")(draft);
        }
    });
    pass(&it);
    let files = reason_files(&it);
    assert_eq!(files.len(), 1, "{files:?}");
    let text = std::fs::read_to_string(&files[0]).expect("read");
    assert!(text.contains("still has"), "{text}");
    assert!(text.contains("SECRET-TWO"), "{text}");
}

#[test]
fn the_draft_card_carries_the_detail() {
    let it = setup(refuse_with("Reason: unclear\nSECRET-TWO\n"));
    let got = report(&it);
    let card = &drafts(&it)[0];
    let files = reason_files(&it);
    assert_eq!(card.note.as_deref(), Some("unclear"));
    assert_eq!(card.detail.as_deref(), Some("SECRET-TWO"));
    assert_eq!(
        card.detail_file.as_deref(),
        Some(files[0].display().to_string().as_str())
    );
    let detail = got.detail.expect("detail");
    assert_eq!(detail.text, "SECRET-TWO");
    assert_eq!(detail.file, Some(files[0].clone()));
}

#[test]
fn a_failed_drafter_shows_its_cause() {
    let it = setup_full(
        config(),
        vec![issue(7)],
        |_| {},
        "x",
        "fine\nVERDICT: APPROVE",
        failed,
    );
    pass(&it);
    let detail = drafts(&it)[0].detail.clone().expect("detail");
    assert!(detail.contains("the drafter stopped"), "{detail}");
}

#[test]
fn an_unwritable_reason_file_does_not_stop_the_settling() {
    let it = setup(|draft| {
        // A plain file where the reasons folder belongs.
        let reasons = draft.parent().expect("item dir").join("reasons");
        std::fs::write(reasons, "not a folder").expect("reasons file");
        refuse_with("Reason: unclear\nWhy.\n")(draft);
    });
    let got = report(&it);
    assert_eq!(got.detail.expect("detail").file, None);
    assert_eq!(
        edits(&it).last(),
        Some(&(7, s(STATE_NEEDS_HUMAN), s(STATE_RUNNING)))
    );
    assert_eq!(comments(&it).len(), 1);
}

#[test]
fn a_second_pass_replaces_the_failed_card() {
    let it = setup(refuse);
    pass(&it);
    let first = drafts(&it)[0].updated_at;
    std::thread::sleep(std::time::Duration::from_millis(20));
    pass(&it);
    let cards = drafts(&it);
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert_eq!(cards[0].stage, "draft-failed");
    assert!(
        cards[0].updated_at > first,
        "{} vs {first}",
        cards[0].updated_at
    );
}

#[test]
fn a_build_failure_leaves_no_draft_card() {
    let cfg = Config {
        fix_rounds: 0,
        ..config()
    };
    let it = setup_changes_for("002", cfg);
    pass(&it);
    assert!(drafts(&it).is_empty(), "{:?}", drafts(&it));
}

/// A setup where issue 7 carries `factory: running` and is no longer listed, as after a crash.
fn setup_running(issues: Vec<IssueInfo>) -> Intake {
    let it = setup_with(config(), issues, one_plan, "fine\nVERDICT: APPROVE");
    it.tracker.clone().with_labels(7, &[STATE_RUNNING]);
    it
}

fn claim_file(it: &Intake, number: u32) -> std::path::PathBuf {
    it.driver
        .layout()
        .intake_item_dir(&number.to_string())
        .join("claim.json")
}

/// Leaves the claim file of a pass that died, as plain JSON.
fn orphan(it: &Intake, number: u32, jobs: &[&str]) {
    let path = claim_file(it, number);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    let text = serde_json::json!({"item": number.to_string(), "jobs": jobs}).to_string();
    std::fs::write(path, text).expect("claim file");
}

#[test]
fn an_unwritable_claim_file_claims_nothing() {
    let it = setup(one_plan);
    let dir = it.driver.layout().intake_dir();
    std::fs::create_dir_all(&dir).expect("mkdir");
    std::fs::write(dir.join("7"), "not a folder").expect("plain file");
    let err = github_pass(&it.driver, &it.tracker, false).expect_err("no claim file");
    assert!(
        err.to_string().contains("cannot write the claim file"),
        "{err}"
    );
    assert!(edits(&it).is_empty(), "{:?}", edits(&it));
    assert!(comments(&it).is_empty());
}

#[test]
fn an_orphaned_claim_is_settled_once() {
    let it = setup_running(Vec::new());
    orphan(&it, 7, &[]);
    assert_eq!(pass(&it), IntakeOutcome::NoIssue);
    assert_eq!(pass(&it), IntakeOutcome::NoIssue);
    assert_eq!(
        edits(&it),
        vec![(7, s(STATE_NEEDS_HUMAN), s(STATE_RUNNING))]
    );
    let said = comments(&it);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0]
            .1
            .contains("reason: interrupted\nThe pass was cut off before it finished."),
        "{}",
        said[0].1
    );
    assert!(!said[0].1.contains("job:"), "{}", said[0].1);
    assert!(!claim_file(&it, 7).exists());
}

#[test]
fn an_orphaned_claim_names_its_job() {
    let cfg = Config {
        fix_rounds: 0,
        ..config()
    };
    let it = setup_changes_for("002", cfg);
    pass(&it);
    let stages = |it: &Intake| {
        let board = it.driver.store().load().expect("board");
        ["001", "002"].map(|id| board.find(id).expect("job").stage)
    };
    let before = stages(&it);
    assert_eq!(before[0], Stage::Merged);
    {
        let mut state = it.tracker.state.lock().expect("lock");
        state.issues.clear();
        state.comments.clear();
        state.labels.insert(7, s(STATE_RUNNING));
    }
    orphan(&it, 7, &["001", "002"]);
    assert_eq!(pass(&it), IntakeOutcome::NoIssue);
    let said = comments(&it);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].1.contains("reason: interrupted"), "{}", said[0].1);
    assert!(said[0].1.contains("job: 002"), "{}", said[0].1);
    assert_eq!(stages(&it), before);
}

#[test]
fn a_claim_a_person_moved_is_dropped() {
    let moved = setup_running(Vec::new());
    moved
        .tracker
        .state
        .lock()
        .expect("lock")
        .labels
        .insert(7, s("factory"));
    let closed = setup_running(Vec::new());
    closed.tracker.state.lock().expect("lock").closed.insert(7);
    for it in [moved, closed] {
        orphan(&it, 7, &["001"]);
        assert_eq!(pass(&it), IntakeOutcome::NoIssue);
        assert!(edits(&it).is_empty(), "{:?}", edits(&it));
        assert!(comments(&it).is_empty());
        assert!(!claim_file(&it, 7).exists());
    }
}

#[test]
fn a_claim_the_source_cannot_read_is_kept() {
    let it = setup_running(vec![issue(8)]);
    it.tracker
        .clone()
        .with_label_actor(8, "factory", "alice")
        .fail_on("labels_of");
    orphan(&it, 7, &[]);
    pass(&it);
    assert!(claim_file(&it, 7).exists());
    assert!(
        edits(&it)
            .iter()
            .any(|(n, add, _)| *n == 8 && add == &s(STATE_RUNNING)),
        "{:?}",
        edits(&it)
    );
    assert!(edits(&it).iter().all(|(n, _, _)| *n == 8));
}

#[test]
fn a_broken_claim_file_is_left_alone() {
    let it = setup_running(Vec::new());
    let path = claim_file(&it, 7);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    std::fs::write(&path, "{").expect("claim file");
    assert_eq!(pass(&it), IntakeOutcome::NoIssue);
    assert!(edits(&it).is_empty());
    assert_eq!(std::fs::read_to_string(&path).expect("kept"), "{");
}

#[test]
fn a_dry_run_settles_no_claim() {
    let it = setup_running(Vec::new());
    orphan(&it, 7, &[]);
    assert_eq!(
        github_pass(&it.driver, &it.tracker, true).expect("dry run"),
        IntakeOutcome::NoIssue
    );
    assert!(edits(&it).is_empty());
    assert!(claim_file(&it, 7).exists());
}

#[test]
fn the_claim_file_lives_as_long_as_the_claim() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    for refuse in [false, true] {
        let sink = seen.clone();
        let it = setup(move |draft| {
            let file = draft.parent().expect("item dir").join("claim.json");
            sink.lock()
                .expect("lock")
                .push(std::fs::read_to_string(file).expect("claim file while drafting"));
            if refuse {
                std::fs::write(draft.join("refused.md"), "no\n").expect("refuse");
            } else {
                one_plan(draft);
            }
        });
        pass(&it);
        assert!(!claim_file(&it, 7).exists(), "refuse {refuse}");
    }
    for text in seen.lock().expect("lock").iter() {
        let value: serde_json::Value = serde_json::from_str(text).expect("json");
        assert_eq!(value, serde_json::json!({"item": "7", "jobs": []}));
    }
}

#[test]
fn a_source_error_after_the_claim_keeps_the_file() {
    let it = setup(one_plan);
    it.tracker.fail_on("comment");
    github_pass(&it.driver, &it.tracker, false).expect_err("the comment fails");
    let text = std::fs::read_to_string(claim_file(&it, 7)).expect("claim file");
    let value: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(value, serde_json::json!({"item": "7", "jobs": ["001"]}));
}

/// Sets who added the intake label to issue 7, and when.
fn label_event(it: &Intake, actor: &str, at: &str) {
    it.tracker.state.lock().expect("lock").actors.insert(
        (7, "factory".to_string()),
        LabelEvent {
            actor: actor.to_string(),
            at: at.to_string(),
        },
    );
}

/// Issue 7 was labelled by `alice` at `label_at` and edited a year later.
fn setup_edited(label_at: &str) -> Intake {
    let it = setup(one_plan);
    relabel_and_edit(&it, label_at, "2027-01-01T00:00:00Z");
    it
}

fn relabel_and_edit(it: &Intake, label_at: &str, edited_at: &str) {
    label_event(it, "alice", label_at);
    it.tracker.clone().with_edited_at(7, edited_at);
}

fn skipped_json(it: &Intake) -> std::path::PathBuf {
    it.driver.layout().intake_dir().join("skipped.json")
}

#[test]
fn an_edited_issue_is_told_once_per_label() {
    let it = setup_edited("2026-12-01T00:00:00Z");
    assert_eq!(pass(&it), IntakeOutcome::NoIssue);
    assert_eq!(pass(&it), IntakeOutcome::NoIssue);
    assert_eq!(
        comments(&it),
        vec![(
            7,
            "factory: skipped\nThis issue was edited after the intake label was set. \
             A trusted user must remove the label and add it again."
                .to_string()
        )]
    );
    assert!(edits(&it).is_empty());
    // A new label event that is followed by another edit is told again.
    relabel_and_edit(&it, "2026-12-02T00:00:00Z", "2026-12-03T00:00:00Z");
    pass(&it);
    assert_eq!(comments(&it).len(), 2);
}

#[test]
fn an_untrusted_label_posts_nothing() {
    let it = setup(one_plan);
    label_event(&it, "mallory", "2026-12-01T00:00:00Z");
    let report = report(&it);
    assert_eq!(report.outcome, IntakeOutcome::NoIssue);
    assert_eq!(
        report.skipped,
        vec![Skip {
            key: WorkKey::Issue(7),
            why: SkipReason::Untrusted
        }]
    );
    assert!(comments(&it).is_empty());
    assert!(edits(&it).is_empty());
}

#[test]
fn a_failed_skip_comment_is_tried_again() {
    let it = setup_edited("2026-12-01T00:00:00Z");
    it.tracker.fail_on("comment");
    assert_eq!(pass(&it), IntakeOutcome::NoIssue);
    assert!(comments(&it).is_empty());
    it.tracker.clear_failures();
    assert_eq!(pass(&it), IntakeOutcome::NoIssue);
    assert_eq!(comments(&it).len(), 1);
}

#[test]
fn an_unwritable_told_file_posts_nothing() {
    let it = setup_edited("2026-12-01T00:00:00Z");
    let dir = it.driver.layout().intake_dir();
    std::fs::create_dir_all(&dir).expect("mkdir");
    std::fs::write(dir.join("7"), "not a folder").expect("plain file");
    assert_eq!(pass(&it), IntakeOutcome::NoIssue);
    assert!(comments(&it).is_empty());
}

#[test]
fn a_dry_run_writes_and_posts_nothing() {
    let it = setup_edited("2026-12-01T00:00:00Z");
    let report = run_intake(
        &it.driver,
        &GithubSource::new(it.driver.config(), &it.tracker),
        true,
    )
    .expect("dry run");
    assert_eq!(report.outcome, IntakeOutcome::NoIssue);
    assert_eq!(report.skipped.len(), 1);
    assert!(comments(&it).is_empty());
    assert!(!skipped_json(&it).exists());
    assert!(!it.driver.layout().intake_item_dir("7").exists());
}

#[test]
fn skipped_json_is_replaced_by_the_next_pass() {
    let it = setup_edited("2026-12-01T00:00:00Z");
    pass(&it);
    assert_eq!(
        factory_engine::read_skipped(it.driver.layout()),
        vec![
            "skipped #7: edited after the label was set. Remove the label and add it again."
                .to_string()
        ]
    );
    it.tracker.state.lock().expect("lock").issues.clear();
    pass(&it);
    assert!(factory_engine::read_skipped(it.driver.layout()).is_empty());
    assert!(skipped_json(&it).exists());
}

/// A source with one scripted item that records what the pass asks of it.
struct FakeSource {
    item: Option<WorkItem>,
    calls: Mutex<Vec<String>>,
}

impl FakeSource {
    fn new(item: WorkItem) -> FakeSource {
        FakeSource {
            item: Some(item),
            calls: Mutex::new(Vec::new()),
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().expect("lock").clone()
    }

    fn record(&self, call: String) -> Result<(), EngineError> {
        self.calls.lock().expect("lock").push(call);
        Ok(())
    }
}

impl WorkSource for FakeSource {
    fn pick(&self) -> Result<Picked, EngineError> {
        Ok(Picked {
            item: self.item.clone(),
            skipped: Vec::new(),
        })
    }

    fn tell_skipped(&self, _skip: &Skip) -> Result<(), EngineError> {
        Ok(())
    }

    fn is_claimed(&self, _key: &WorkKey) -> Result<bool, EngineError> {
        Ok(false)
    }

    fn claim(&self, _item: &WorkItem) -> Result<(), EngineError> {
        self.record("claim".to_string())
    }

    fn picked_up(&self, _item: &WorkItem, jobs: &[String]) -> Result<(), EngineError> {
        self.record(format!("picked_up {}", jobs.join(", ")))
    }

    fn merged(
        &self,
        _driver: &Driver,
        _item: &WorkItem,
        jobs: &[String],
    ) -> Result<(), EngineError> {
        self.record(format!("merged {}", jobs.join(", ")))
    }

    fn failed(&self, _item: &WorkItem, code: &str, job: Option<&str>) -> Result<(), EngineError> {
        self.record(format!("failed {code} {}", job.unwrap_or("-")))
    }
}

fn card_item(title: &str, refusal: Option<&'static str>) -> WorkItem {
    WorkItem {
        key: WorkKey::card("d9824bdc-8445-4327-be8b-5b47500af6ce").expect("id"),
        title: title.to_string(),
        body: "Please.".to_string(),
        refusal,
    }
}

fn card_key() -> WorkKey {
    WorkKey::card("d9824bdc84454327be8b5b47500af6ce").expect("id")
}

#[test]
fn a_card_item_runs_the_same_pass() {
    let it = setup(one_plan);
    let source = FakeSource::new(card_item("Add a button", None));
    let out = run_intake(&it.driver, &source, false)
        .expect("pass")
        .outcome;
    assert_eq!(
        out,
        IntakeOutcome::Merged {
            item: card_key(),
            jobs: vec!["001".to_string()]
        }
    );
    assert_eq!(source.calls(), ["claim", "picked_up 001", "merged 001"]);
    let board = it.driver.store().load().expect("board");
    assert_eq!(
        board.jobs[0].intake_card.as_deref(),
        Some("d9824bdc84454327be8b5b47500af6ce")
    );
    assert!(board.jobs[0].issues.is_empty());
    assert!(it.tracker.calls().is_empty(), "{:?}", it.tracker.calls());
}

#[test]
fn a_refused_item_starts_no_agent() {
    let it = setup(one_plan);
    let source = FakeSource::new(card_item("x", Some("card-too-long")));
    let out = run_intake(&it.driver, &source, false)
        .expect("pass")
        .outcome;
    assert_eq!(
        out,
        IntakeOutcome::Failed {
            item: card_key(),
            reason: "card-too-long".to_string()
        }
    );
    assert_eq!(source.calls(), ["claim", "failed card-too-long -"]);
    assert!(it.script.drafter_specs.lock().expect("specs").is_empty());
    let cards = drafts(&it);
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert_eq!(cards[0].slug, "card-5b47500af6ce");
    assert_eq!(cards[0].stage, "draft-failed");
    assert_eq!(cards[0].note.as_deref(), Some("card-too-long"));
    assert_eq!(cards[0].issue, None);
}

#[test]
fn a_card_job_has_no_issue_even_with_a_link_in_its_title() {
    let it = setup(one_plan);
    let source = FakeSource::new(card_item(
        "Fix https://github.com/o/r/issues/99 and #12",
        None,
    ));
    let out = run_intake(&it.driver, &source, false)
        .expect("pass")
        .outcome;
    assert!(matches!(out, IntakeOutcome::Merged { .. }), "{out:?}");
    let board = it.driver.store().load().expect("board");
    let job = &board.jobs[0];
    assert!(job.issues.is_empty(), "{:?}", job.issues);
    assert_eq!(job.intake_issue, None);
    assert!(!job.feature.contains('#'), "{}", job.feature);
    assert!(it.tracker.calls().is_empty(), "{:?}", it.tracker.calls());
}

#[test]
fn an_empty_title_becomes_untitled_card() {
    let it = setup(one_plan);
    let source = FakeSource::new(card_item("  ", None));
    run_intake(&it.driver, &source, false).expect("pass");
    let board = it.driver.store().load().expect("board");
    assert_eq!(board.jobs[0].feature, "untitled card");
}

#[test]
fn a_dry_run_of_a_card_claims_nothing() {
    let it = setup(one_plan);
    let source = FakeSource::new(card_item("Add a button", None));
    let out = run_intake(&it.driver, &source, true)
        .expect("dry run")
        .outcome;
    assert!(
        matches!(&out, IntakeOutcome::DryRun { item, .. } if *item == card_key()),
        "{out:?}"
    );
    assert!(source.calls().is_empty(), "{:?}", source.calls());
    assert!(it.script.drafter_specs.lock().expect("specs").is_empty());
}
