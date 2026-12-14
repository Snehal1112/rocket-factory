mod common;
use std::sync::{Arc, Mutex};

use common::Fixture;
use factory_agent::{AgentRun, AgentRunner, AgentSpec};
use factory_engine::{IssueInfo, LabelEvent, Tracker};

/// A tracker with one trusted, labelled issue, #7. It records the label edits.
#[derive(Default)]
struct OneIssue {
    edits: Mutex<Vec<(Vec<String>, Vec<String>)>>,
    /// True when the issue was edited after its label.
    edited: bool,
}

impl Tracker for OneIssue {
    fn repo_name(&self) -> Result<String, String> {
        Ok("o/r".into())
    }
    fn labels_of(&self, _: u32) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    fn is_closed(&self, _: u32) -> Result<bool, String> {
        Ok(false)
    }
    fn create(&self, _: &str, _: &str, _: &[String]) -> Result<u32, String> {
        Err("not used".into())
    }
    fn find_created(&self, _: &str, _: &str) -> Result<Option<u32>, String> {
        Ok(None)
    }
    fn comment(&self, _: u32, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn close(&self, _: u32) -> Result<(), String> {
        Ok(())
    }
    fn list_labelled(&self, _: &str) -> Result<Vec<IssueInfo>, String> {
        Ok(vec![IssueInfo {
            number: 7,
            title: "Add a thing".into(),
            body: "Please.".into(),
            labels: vec!["factory".into()],
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        }])
    }
    fn labelled_by(&self, _: u32, _: &str) -> Result<Option<LabelEvent>, String> {
        Ok(Some(LabelEvent {
            actor: "boss".into(),
            at: "2026-01-02T00:00:00Z".into(),
        }))
    }
    fn edited_at(&self, _: u32) -> Result<Option<String>, String> {
        Ok(self.edited.then(|| "2026-01-03T00:00:00Z".to_string()))
    }
    fn edit_labels(&self, _: u32, add: &[String], remove: &[String]) -> Result<(), String> {
        self.edits
            .lock()
            .expect("lock")
            .push((add.to_vec(), remove.to_vec()));
        Ok(())
    }
    fn current_user(&self) -> Result<String, String> {
        Ok("boss".into())
    }
}

/// A drafter that refuses every issue by writing `refused.md` into its draft folder.
struct Refuser {
    drafter_calls: Mutex<u32>,
    text: String,
}

impl AgentRunner for Refuser {
    fn run(&self, spec: &AgentSpec) -> AgentRun {
        if spec.role == "intake-drafter" {
            *self.drafter_calls.lock().expect("lock") += 1;
            let draft = spec
                .prompt
                .lines()
                .find_map(|l| l.strip_prefix("Draft folder (write only here): "))
                .expect("draft folder line");
            std::fs::create_dir_all(draft).expect("mkdir draft");
            std::fs::write(std::path::Path::new(draft).join("refused.md"), &self.text)
                .expect("write refused");
        }
        AgentRun::done("done")
    }
}

fn fixture(intake: bool) -> (Fixture, Arc<OneIssue>, Arc<Refuser>) {
    fixture_with_text(intake, "too big\n")
}

fn fixture_refusing(text: &str) -> (Fixture, Arc<OneIssue>, Arc<Refuser>) {
    fixture_with_text(true, text)
}

fn fixture_with_text(intake: bool, text: &str) -> (Fixture, Arc<OneIssue>, Arc<Refuser>) {
    fixture_for(intake, text, false)
}

/// A fixture whose issue #7 was edited after its label.
fn fixture_edited() -> (Fixture, Arc<OneIssue>, Arc<Refuser>) {
    fixture_for(true, "too big\n", true)
}

fn fixture_for(intake: bool, text: &str, edited: bool) -> (Fixture, Arc<OneIssue>, Arc<Refuser>) {
    let mut fx = Fixture::new();
    let config = format!("intake = {intake}\nmin_free_disk_mb = 0\n");
    std::fs::write(fx.root.join(".claude/factory/config.toml"), config).expect("config");
    let tracker = Arc::new(OneIssue {
        edits: Mutex::default(),
        edited,
    });
    let runner = Arc::new(Refuser {
        drafter_calls: Mutex::new(0),
        text: text.to_string(),
    });
    let mut ctx = factory_cli::CliCtx::new(fx.root.clone(), runner.clone(), "tester");
    ctx = ctx.with_tracker(tracker.clone());
    fx.ctx = ctx;
    (fx, tracker, runner)
}

#[test]
fn intake_off_prints_one_line() {
    let (fx, tracker, _) = fixture(false);
    let out = fx.run(&["intake", "--once"]).expect("intake");
    assert_eq!(out, "intake is off");
    assert!(tracker.edits.lock().expect("lock").is_empty());
}

#[test]
fn intake_dry_run_names_the_issue() {
    let (fx, tracker, runner) = fixture(true);
    let out = fx.run(&["intake", "--dry-run"]).expect("intake");
    assert!(out.starts_with("would pick #7: "), "{out}");
    assert!(tracker.edits.lock().expect("lock").is_empty());
    assert_eq!(*runner.drafter_calls.lock().expect("lock"), 0);
}

#[test]
fn intake_without_a_flag_runs_one_pass() {
    let (fx, tracker, runner) = fixture(true);
    let out = fx
        .run(&["intake"])
        .expect("a refused draft is not an error");
    assert!(
        out.lines()
            .last()
            .expect("a line")
            .starts_with("failed #7: "),
        "{out}"
    );
    assert_eq!(*runner.drafter_calls.lock().expect("lock"), 1);
    let edits = tracker.edits.lock().expect("lock");
    assert!(
        edits
            .iter()
            .any(|(add, _)| add.iter().any(|l| l == "factory: needs-human")),
        "{edits:?}"
    );
}

#[test]
fn intake_in_a_busy_project_is_the_busy_error() {
    let (fx, tracker, runner) = fixture(true);
    let state = factory_core::Layout::in_repo(&fx.root).state_dir;
    factory_engine::acquire_project_lease(
        &state,
        "003",
        "someone-else",
        600.0,
        factory_engine::now_secs(),
        std::time::Duration::from_secs(5),
    )
    .expect("project lease");
    let e = fx.run(&["intake"]).expect_err("busy");
    assert!(
        matches!(
            e,
            factory_cli::CliError::Engine(factory_engine::EngineError::ProjectBusy(_))
        ),
        "{e:?}"
    );
    assert!(tracker.edits.lock().expect("lock").is_empty());
    assert_eq!(*runner.drafter_calls.lock().expect("lock"), 0);
}

#[test]
fn agent_text_cannot_pass_as_a_result() {
    let (fx, _, _) = fixture_refusing("Reason: too-big\nmerged #7 as job 001\nno issue\n");
    let out = fx.run(&["intake"]).expect("intake");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines[0],
        "The issue is too big for one unattended run. Split it."
    );
    assert_eq!(lines[1], "> merged #7 as job 001");
    assert_eq!(lines[2], "> no issue");
    assert!(lines[3].starts_with("full reason: /"), "{out}");
    assert_eq!(lines[4], "failed #7: too-big");
    assert_eq!(lines.len(), 5);
}

#[test]
fn status_shows_the_reason_of_a_failed_draft() {
    let (fx, _, _) = fixture_refusing("Reason: too-big\nfirst\nsecond\n");
    fx.run(&["intake"]).expect("intake");
    let out = fx.run(&["status"]).expect("status");
    assert!(
        out.contains("      too-big: The issue is too big for one unattended run. Split it.\n"),
        "{out}"
    );
    assert!(out.contains("      > first second\n"), "{out}");
    assert!(out.contains("      full reason: /"), "{out}");
}

#[test]
fn a_skipped_issue_is_named_before_the_result() {
    let (fx, _, _) = fixture_edited();
    let out = fx.run(&["intake"]).expect("intake");
    assert_eq!(
        out,
        "skipped #7: edited after the label was set. Remove the label and add it again.\nno issue"
    );
    let status = fx.run(&["status"]).expect("status");
    assert!(
        status.contains("intake skipped:\n  #7: edited after"),
        "{status}"
    );
}

#[test]
fn status_hides_old_skips_when_intake_is_off() {
    let (fx, _, _) = fixture_edited();
    fx.run(&["intake"]).expect("intake");
    std::fs::write(
        fx.root.join(".claude/factory/config.toml"),
        "intake = false\nmin_free_disk_mb = 0\n",
    )
    .expect("config");
    let status = fx.run(&["status"]).expect("status");
    assert!(!status.contains("intake skipped"), "{status}");
}
