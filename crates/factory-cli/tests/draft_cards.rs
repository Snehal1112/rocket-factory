mod common;

use common::Fixture;
use factory_core::gate_record::{read, GateKey, GateResult, GATES_FILE};

const SPEC: &str = "docs/superpowers/specs";

fn spec_file(fx: &Fixture, slug: &str) -> std::path::PathBuf {
    let date = factory_engine::today();
    fx.root.join(SPEC).join(format!("{date}-{slug}-design.md"))
}

#[test]
fn spec_start_stage_resume_round_trip() {
    let fx = Fixture::new();
    let date = factory_engine::today();
    let rel = format!("{SPEC}/{date}-demo-design.md");
    let out = fx
        .run(&["spec", "start", "demo", "a demo feature"])
        .expect("start");
    assert_eq!(
        out,
        format!("draft demo\nstage interviewing\nfile {rel} (missing)")
    );
    fx.run(&["spec", "stage", "demo", "writing-spec"])
        .expect("stage");
    std::fs::create_dir_all(spec_file(&fx, "demo").parent().expect("parent")).expect("mkdir");
    std::fs::write(spec_file(&fx, "demo"), "# spec\n").expect("write");
    let out = fx.run(&["spec", "resume", "demo"]).expect("resume");
    assert_eq!(
        out,
        format!("draft demo\nstage writing-spec\nfile {rel} (exists)")
    );
    let err = fx
        .run(&["spec", "start", "demo", "again"])
        .expect_err("duplicate");
    assert!(err.to_string().contains("already exists"), "{err}");
    let err = fx
        .run(&["spec", "stage", "demo", "nope"])
        .expect_err("bad stage");
    assert!(err.to_string().contains("unknown draft stage"), "{err}");
    let err = fx.run(&["spec", "resume", "ghost"]).expect_err("no draft");
    assert!(err.to_string().contains("no draft named ghost"), "{err}");
}

#[test]
fn cancel_by_slug_removes_the_card_and_keeps_the_spec_file() {
    let fx = Fixture::new();
    fx.run(&["spec", "start", "demo", "f"]).expect("start");
    let file = spec_file(&fx, "demo");
    std::fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
    std::fs::write(&file, "# spec\n").expect("write");
    let out = fx.run(&["cancel", "demo"]).expect("cancel");
    assert!(out.contains("draft demo cancelled"), "{out}");
    assert!(file.exists());
    assert!(fx.run(&["spec", "resume", "demo"]).is_err());
}

#[test]
fn cancel_of_a_draft_slug_still_removes_the_draft() {
    let fx = Fixture::new();
    fx.run(&["spec", "start", "demo", "f"]).expect("start");
    let out = fx.run(&["cancel", "demo", "--only"]).expect("cancel");
    assert!(out.contains("draft demo cancelled"), "{out}");
    assert!(fx.run(&["spec", "resume", "demo"]).is_err());
}

#[test]
fn cancel_by_number_still_cancels_a_job() {
    let fx = Fixture::new();
    fx.run(&["new", "hello", "f"]).expect("new");
    let out = fx.run(&["cancel", "1"]).expect("cancel");
    assert_eq!(out, "job 001 cancelled");
}

#[test]
fn cancel_of_an_unknown_slug_is_a_clear_error() {
    let fx = Fixture::new();
    let err = fx.run(&["cancel", "ghost"]).expect_err("unknown");
    assert_eq!(err.to_string(), "no job or draft named ghost");
}

#[test]
fn status_lists_drafts() {
    let fx = Fixture::new();
    fx.run(&["spec", "start", "demo", "a demo feature"])
        .expect("start");
    let out = fx.run(&["status"]).expect("status");
    assert!(
        out.contains("drafts:") && out.contains("demo") && out.contains("interviewing"),
        "{out}"
    );
    fx.run(&["new", "hello", "f"]).expect("new");
    let out = fx.run(&["status"]).expect("status");
    assert!(
        out.contains("hello") && out.contains("drafts:") && out.contains("demo"),
        "{out}"
    );
}

#[test]
fn new_prints_the_created_line_first_then_the_warning() {
    let fx = Fixture::new();
    fx.run(&["spec", "start", "demo", "f"]).expect("start");
    let plan = fx.write_plan("plan-01-a.md", 1, "none");
    let folder = plan.parent().expect("plans folder");
    let spec =
        "# Spec\n\n## Goal\n\nBuild the demo so that a user can finish the task in one step.\n\n\
                ## Acceptance criteria\n\n- It is done.\n";
    std::fs::write(folder.join("spec.md"), spec).expect("spec");
    let out = fx
        .run(&[
            "new",
            "demo",
            "f",
            "--plans",
            folder.to_str().expect("utf8"),
        ])
        .expect("new");
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].starts_with("created job "), "{out}");
    assert!(
        lines.contains(&"warning: no decision in this spec was answered by the user"),
        "{out}"
    );
    assert!(
        fx.run(&["spec", "resume", "demo"]).is_err(),
        "the draft is adopted"
    );
}

fn new_output_with_a_review(extra: &[&str]) -> String {
    let fx = Fixture::new();
    fx.run(&["spec", "start", "demo", "f"]).expect("start");
    let plan = fx.write_plan("plan-01-a.md", 1, "none");
    let folder = plan.parent().expect("plans folder");
    let spec =
        "# Spec\n\n## Goal\n\nBuild the demo so that a user can finish the task in one step.\n\n\
                ## Acceptance criteria\n\n- It is done.\n";
    std::fs::write(folder.join("spec.md"), spec).expect("spec");
    let mut args = vec![
        "new",
        "demo",
        "f",
        "--plans",
        folder.to_str().expect("utf8"),
    ];
    args.extend_from_slice(extra);
    fx.run(&args).expect("new")
}

fn assert_one_review_note(out: &str) {
    let notes: Vec<&str> = out
        .lines()
        .filter(|l| l.starts_with("note: spec review "))
        .collect();
    assert_eq!(notes.len(), 1, "{out}");
    assert!(
        notes[0].starts_with("note: spec review approved, saved at "),
        "{out}"
    );
    assert!(
        out.lines()
            .next()
            .expect("first line")
            .starts_with("created job "),
        "{out}"
    );
}

#[test]
fn new_prints_the_spec_review_note_once_after_created() {
    assert_one_review_note(&new_output_with_a_review(&[]));
}

#[test]
fn new_one_job_prints_the_spec_review_note_once() {
    assert_one_review_note(&new_output_with_a_review(&["--one-job"]));
}

#[test]
fn spec_start_refuses_a_digit_only_slug() {
    let fx = Fixture::new();
    let err = fx.run(&["spec", "start", "12", "f"]).expect_err("digits");
    assert!(
        err.to_string()
            .contains("a draft slug cannot be only digits"),
        "{err}"
    );
    let status = fx.run(&["status"]).expect("status");
    assert!(!status.contains("drafts:"), "{status}");
}

/// The job folders of every job on the board.
fn job_dirs(fx: &Fixture) -> Vec<std::path::PathBuf> {
    let layout = factory_core::Layout::in_repo(&fx.root);
    let board =
        factory_engine::BoardStore::new(&layout.board_file(), std::time::Duration::from_secs(15))
            .load()
            .expect("board");
    board.jobs.iter().map(|j| layout.job_dir(&j.dir)).collect()
}

/// Writes a two-plan folder with a valid spec and returns its path.
fn two_plan_folder(fx: &Fixture) -> std::path::PathBuf {
    let second = fx.write_plan("plan-02-b.md", 1, "none");
    let first = fx.write_plan("plan-01-a.md", 1, second.to_str().expect("utf8"));
    let folder = first.parent().expect("plans folder").to_path_buf();
    let spec =
        "# Spec\n\n## Goal\n\nBuild the demo so that a user can finish the task in one step.\n\n\
                ## Acceptance criteria\n\n- It is done.\n";
    std::fs::write(folder.join("spec.md"), spec).expect("spec");
    folder
}

fn enable_gate_record(fx: &Fixture) {
    let path = fx.root.join(".claude/factory/config.toml");
    let mut text = std::fs::read_to_string(&path).expect("config");
    text.push_str("gate_record = true\n");
    std::fs::write(path, text).expect("config");
}

#[test]
fn new_writes_spec_gates_into_every_job_of_a_series() {
    let fx = Fixture::new();
    enable_gate_record(&fx);
    let folder = two_plan_folder(&fx);
    let out = fx
        .run(&[
            "new",
            "demo",
            "f",
            "--plans",
            folder.to_str().expect("utf8"),
        ])
        .expect("new");
    let dirs = job_dirs(&fx);
    assert_eq!(dirs.len(), 2, "{out}");
    let layout = factory_core::Layout::in_repo(&fx.root);
    let review_name: String = std::fs::read_dir(layout.spec_reviews_dir())
        .expect("spec reviews dir")
        .filter_map(|e| {
            e.ok()?
                .path()
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .find(|stem| stem != "usage")
        .expect("review file");
    for dir in dirs {
        let lines = read(&dir);
        let keys: Vec<_> = lines.iter().map(|l| (l.gate, l.result)).collect();
        assert_eq!(
            keys,
            vec![
                (GateKey::SpecCheck, GateResult::Pass),
                (GateKey::SpecReview, GateResult::Pass)
            ],
            "{out}"
        );
        assert_eq!(
            lines[1].detail,
            format!("approved, review {}", &review_name[..8]),
            "{out}"
        );
    }
}

/// A spec reviewer that never approves.
struct ChangesRunner;

impl factory_agent::AgentRunner for ChangesRunner {
    fn run(&self, _spec: &factory_agent::AgentSpec) -> factory_agent::AgentRun {
        factory_agent::AgentRun::done("- [blocker] unclear goal\nVERDICT: CHANGES")
    }
}

#[test]
fn an_accepted_unapproved_spec_review_is_waived() {
    let mut fx = Fixture::new();
    enable_gate_record(&fx);
    fx.ctx = factory_cli::CliCtx::new(
        fx.root.clone(),
        std::sync::Arc::new(ChangesRunner),
        "tester",
    );
    let folder = two_plan_folder(&fx);
    fx.run(&[
        "new",
        "demo",
        "f",
        "--plans",
        folder.to_str().expect("utf8"),
        "--accept-spec",
        "checked by hand",
    ])
    .expect("new");
    let layout = factory_core::Layout::in_repo(&fx.root);
    let stem: String = std::fs::read_dir(layout.spec_reviews_dir())
        .expect("spec reviews dir")
        .filter_map(|e| {
            e.ok()?
                .path()
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .find(|stem| stem != "usage")
        .expect("review file");
    let lines = read(&job_dirs(&fx)[0]);
    let review = lines
        .iter()
        .find(|l| l.gate == GateKey::SpecReview)
        .expect("spec-review line");
    assert_eq!(review.result, GateResult::Waived);
    assert_eq!(
        review.detail,
        format!("not approved, review {}", &stem[..8])
    );
}

/// A one-plan folder whose plan lacks the `**Interfaces:**` marker when `warn` is set.
fn spec_check_detail(warn: bool) -> String {
    let fx = Fixture::new();
    enable_gate_record(&fx);
    let interfaces = if warn {
        ""
    } else {
        "**Interfaces:**\n\n- None.\n\n"
    };
    let plan = format!(
        "# Plan 01: demo\n\n> **Spec:** docs/spec.md\n> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.\n\n## File Structure\n\n- `a.txt` - the file.\n\n### Task 1: t\n\n{interfaces}## Review Focus\n\n1. It works.\n\nNext plan: none\n"
    );
    let folder = fx.tmp.path().join("series");
    std::fs::create_dir_all(&folder).expect("folder");
    std::fs::write(folder.join("plan-01-a.md"), plan).expect("plan");
    let spec = "# Spec\n\n## Goal\n\nBuild the demo so that a user can finish the task in one step.\n\n\
                ## Acceptance criteria\n\n- It is done.\n\n## Decisions\n\n- Shape. Chosen: A. Decided by: user\n";
    std::fs::write(folder.join("spec.md"), spec).expect("spec");
    let out = fx
        .run(&[
            "new",
            "demo",
            "f",
            "--plans",
            folder.to_str().expect("utf8"),
        ])
        .expect("new");
    let dirs = job_dirs(&fx);
    let lines = read(&dirs[0]);
    let check = lines
        .iter()
        .find(|l| l.gate == GateKey::SpecCheck)
        .unwrap_or_else(|| panic!("spec-check line: {out}"));
    check.detail.clone()
}

#[test]
fn the_spec_check_names_its_first_warning() {
    let detail = spec_check_detail(true);
    assert!(detail.starts_with("1 plan warnings, "), "{detail}");
    assert!(
        detail.ends_with("; first: plan-01-a.md task 1 has no **Interfaces:**"),
        "{detail}"
    );
    assert!(!detail.contains('\n'), "{detail}");
    let clean = spec_check_detail(false);
    assert_eq!(clean, "0 plan warnings, 0 decision warnings");
}

#[test]
fn no_spec_gates_when_the_setting_is_off() {
    let fx = Fixture::new();
    let folder = two_plan_folder(&fx);
    fx.run(&[
        "new",
        "demo",
        "f",
        "--plans",
        folder.to_str().expect("utf8"),
    ])
    .expect("new");
    let dirs = job_dirs(&fx);
    assert_eq!(dirs.len(), 2);
    for dir in dirs {
        assert!(!dir.join(GATES_FILE).exists());
    }
}
