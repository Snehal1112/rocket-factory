mod common;
use common::{
    approved_job, approved_job_config, approving_runner, with_tracker, FakeTracker, MergeFixture,
};
use factory_core::{Config, LastReview, Stage};
use factory_engine::{merge_stage, minor_tickets_step, MergeResult, MINORS_FILE};

const REVIEW: &str =
    "- [minor] first nit\n- [minor] [fixed] done nit\n- [minor] second nit\nVERDICT: APPROVE\n";

/// Records a last review with the given text in the job folder, before the merge.
fn with_review(fx: &MergeFixture, text: &str) {
    let job = fx.driver.job(&fx.id).expect("job");
    std::fs::write(fx.driver.job_dir(&job).join("review-code-r1.md"), text).expect("review");
    fx.driver
        .store()
        .update_job(&fx.id, |j| {
            j.last_review = Some(LastReview {
                round: 1,
                verdict: "approve".into(),
                blockers: 0,
                file: "review-code-r1.md".into(),
                source: "build".into(),
            });
            Ok(())
        })
        .expect("last review");
}

/// Writes the given review files, then records `last` as the last review of round 1.
fn with_reviews(fx: &MergeFixture, files: &[(&str, &str)], last: &str) {
    let job = fx.driver.job(&fx.id).expect("job");
    for (name, text) in files {
        std::fs::write(fx.driver.job_dir(&job).join(name), text).expect("review");
    }
    fx.driver
        .store()
        .update_job(&fx.id, |j| {
            j.last_review = Some(LastReview {
                round: 1,
                verdict: "approve".into(),
                blockers: 0,
                file: last.into(),
                source: if last.contains("sync") {
                    "sync"
                } else {
                    "build"
                }
                .into(),
            });
            Ok(())
        })
        .expect("last review");
}

/// The checklist items of the first created ticket, and its body.
fn created(t: &FakeTracker) -> (Vec<String>, String) {
    let s = t.state.lock().expect("lock");
    let body = s.created[0].1.clone();
    let items = body
        .lines()
        .filter(|l| l.starts_with("- [ ]"))
        .map(str::to_string)
        .collect();
    (items, body)
}

fn merge(fx: &MergeFixture) {
    assert!(matches!(
        merge_stage(&fx.driver, &fx.id).expect("merge"),
        MergeResult::Merged(_)
    ));
}

fn minors_file(fx: &MergeFixture) -> std::path::PathBuf {
    fx.driver
        .job_dir(&fx.driver.job(&fx.id).expect("job"))
        .join(MINORS_FILE)
}

fn merged(text: &str, tracker: &FakeTracker) -> MergeFixture {
    let fx = with_tracker(approved_job(), tracker.clone());
    with_review(&fx, text);
    merge(&fx);
    fx
}

/// Makes the next `write_atomic` of `name` in the job folder fail, by putting a folder at its temp path.
fn block_write(fx: &MergeFixture, name: &str) {
    let job = fx.driver.job(&fx.id).expect("job");
    let tmp = fx
        .driver
        .job_dir(&job)
        .join(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::create_dir(tmp).expect("block");
}

#[test]
fn an_unrecordable_minor_ticket_reports_its_number() {
    let t = FakeTracker::new("o/r");
    let fx = with_tracker(approved_job(), t.clone());
    with_review(&fx, REVIEW);
    block_write(&fx, MINORS_FILE);
    merge(&fx);
    assert_eq!(t.count("create Minor review findings from job"), 1);
    assert!(!minors_file(&fx).exists());
    let job = fx.driver.job(&fx.id).expect("job");
    assert_eq!(job.stage, Stage::Merged);
    let ledger =
        std::fs::read_to_string(fx.driver.job_dir(&job).join("progress.md")).expect("ledger");
    assert!(
        ledger.contains("created #201 but could not record it in minors.json"),
        "{ledger}"
    );
}

#[test]
fn minors_after_a_sync_include_the_round_review() {
    let t = FakeTracker::new("o/r");
    let fx = with_tracker(approved_job(), t.clone());
    with_reviews(
        &fx,
        &[
            (
                "review-code-r1.md",
                "- [minor] first nit\nVERDICT: APPROVE\n",
            ),
            (
                "review-code-r1-sync1.md",
                "- [minor] sync nit\n- [minor] first nit\nVERDICT: APPROVE\n",
            ),
        ],
        "review-code-r1-sync1.md",
    );
    merge(&fx);
    let (items, body) = created(&t);
    assert_eq!(
        items,
        vec!["- [ ] - [minor] first nit", "- [ ] - [minor] sync nit"]
    );
    assert!(
        body.contains("Review files review-code-r1.md, review-code-r1-sync1.md."),
        "{body}"
    );
}

#[test]
fn minors_include_the_rebase_review() {
    let t = FakeTracker::new("o/r");
    let fx = with_tracker(approved_job(), t.clone());
    with_reviews(
        &fx,
        &[
            ("review-code-r1.md", "- [minor] a nit\nVERDICT: APPROVE\n"),
            (
                "review-code-r1-rebase.md",
                "- [minor] rebase nit\nVERDICT: APPROVE\n",
            ),
        ],
        "review-code-r1-rebase.md",
    );
    merge(&fx);
    let (items, _) = created(&t);
    assert_eq!(
        items,
        vec!["- [ ] - [minor] a nit", "- [ ] - [minor] rebase nit"]
    );
}

#[test]
fn minors_read_a_last_review_file_outside_the_round_names() {
    let t = FakeTracker::new("o/r");
    let fx = with_tracker(approved_job(), t.clone());
    with_reviews(
        &fx,
        &[(
            "review-code-old.md",
            "- [minor] old nit\nVERDICT: APPROVE\n",
        )],
        "review-code-old.md",
    );
    merge(&fx);
    let (items, body) = created(&t);
    assert_eq!(items, vec!["- [ ] - [minor] old nit"]);
    assert!(body.contains("review-code-old.md"), "{body}");
}

#[test]
fn a_merged_job_files_one_minor_ticket() {
    let t = FakeTracker::new("o/r");
    let fx = merged(REVIEW, &t);
    assert_eq!(t.count("create Minor review findings from job"), 1);
    let s = t.state.lock().expect("lock");
    let (title, body, labels) = &s.created[0];
    assert!(
        title.contains(&fx.id) && title.ends_with("hello"),
        "{title}"
    );
    assert_eq!(body.lines().filter(|l| l.starts_with("- [ ]")).count(), 2);
    assert!(body.contains("review-code-r1.md") && body.contains(&fx.id));
    assert!(labels.is_empty());
    drop(s);
    let stored = std::fs::read_to_string(minors_file(&fx)).expect("minors.json");
    assert!(stored.contains("201"), "{stored}");
}

#[test]
fn minor_tickets_are_idempotent() {
    let t = FakeTracker::new("o/r");
    let fx = merged(REVIEW, &t);
    let report = minor_tickets_step(&fx.driver, &fx.id, false).expect("step");
    assert!(report.skipped && !report.failed, "{report:?}");
    assert_eq!(t.count("create"), 1);
}

#[test]
fn no_open_minors_no_ticket() {
    let t = FakeTracker::new("o/r");
    let fx = merged("- [minor] [fixed] done\nVERDICT: APPROVE\n", &t);
    assert_eq!(t.count("create"), 0);
    assert!(!minors_file(&fx).exists());
}

#[test]
fn minor_tickets_off_files_nothing() {
    let t = FakeTracker::new("o/r");
    let config = Config {
        minor_tickets: false,
        ..Config::default()
    };
    let fx = with_tracker(approved_job_config(approving_runner(3), config), t.clone());
    with_review(&fx, REVIEW);
    merge(&fx);
    let report = minor_tickets_step(&fx.driver, &fx.id, false).expect("step");
    assert!(report.skipped, "{report:?}");
    assert_eq!(t.count("create"), 0);
}

#[test]
fn a_series_job_files_its_minor_ticket() {
    let t = FakeTracker::new("o/r");
    let fx = with_tracker(approved_job(), t.clone());
    with_review(&fx, REVIEW);
    fx.driver
        .store()
        .update_job(&fx.id, |j| {
            j.series = Some(factory_core::SeriesPos {
                plan_file: "p".into(),
                index: 1,
                total: 3,
                id: None,
            });
            Ok(())
        })
        .expect("series");
    merge(&fx);
    assert_eq!(t.count("create Minor review findings from job"), 1);
}

#[test]
fn a_tracker_failure_keeps_the_merge() {
    let t = FakeTracker::new("o/r");
    t.fail_on("create");
    let fx = merged(REVIEW, &t);
    assert_eq!(fx.driver.job(&fx.id).expect("job").stage, Stage::Merged);
    assert!(!minors_file(&fx).exists());
    t.clear_failures();
    let report = minor_tickets_step(&fx.driver, &fx.id, false).expect("step");
    assert!(!report.failed, "{report:?}");
    assert!(minors_file(&fx).exists());
}

#[test]
fn a_card_job_files_no_minor_ticket() {
    let t = FakeTracker::new("o/r");
    let fx = with_tracker(approved_job(), t.clone());
    with_review(&fx, REVIEW);
    fx.driver
        .store()
        .update_job(&fx.id, |j| {
            j.intake_card = Some("d9824bdc84454327be8b5b47500af6ce".to_string());
            Ok(())
        })
        .expect("intake card");
    merge(&fx);
    let report = minor_tickets_step(&fx.driver, &fx.id, false).expect("step");
    assert!(report.skipped && !report.failed, "{report:?}");
    assert_eq!(t.count("create"), 0);
    assert!(!minors_file(&fx).exists());
}

#[test]
fn the_minor_ticket_step_skips_an_intake_job() {
    let t = FakeTracker::new("o/r");
    let fx = with_tracker(approved_job(), t.clone());
    with_review(&fx, REVIEW);
    fx.driver
        .store()
        .update_job(&fx.id, |j| {
            j.intake_issue = Some(7);
            Ok(())
        })
        .expect("intake issue");
    merge(&fx);
    let report = minor_tickets_step(&fx.driver, &fx.id, false).expect("step");
    assert!(report.skipped && !report.failed, "{report:?}");
    assert_eq!(t.count("create"), 0);
    assert!(!minors_file(&fx).exists());
}
