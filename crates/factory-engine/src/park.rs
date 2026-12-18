//! Parks a job and records why, with the evidence, in `park.json`.

use std::path::Path;

use factory_core::{
    gate_record::{ApprovedBy, GateKey, GateResult},
    next_with_resume, open_blockers, park_summary, ParkKind, ParkPart, ParkRecord, ResumeAt, Stage,
};

use crate::decide::risk_summary;
use crate::gate_record::{fail_key, offers_approve, GateTarget};
use crate::ports::{log_park, now, now_whole_secs, set_stage_logged};
use crate::{Engine, EngineError, StageOutcome};

/// The reviewer's open `[blocker]` lines, or the whole reply when it has none.
pub(crate) fn blocker_lines(review_text: &str) -> String {
    let blockers = open_blockers(review_text);
    if blockers.is_empty() {
        review_text.to_string()
    } else {
        blockers.join("\n")
    }
}

/// The file that holds the risky paths of the first review of a job.
pub(crate) const RISKY_PATHS_FILE: &str = "risky-paths.txt";

/// Rewrites a ledger line `Ruling: review round N (source) verdict V, B blockers` as `round N (source): v, B blockers`.
/// Lines from older drivers have no source or count, and show `?` for them.
fn round_line(line: &str) -> Option<String> {
    let rest = line.strip_prefix("Ruling: ")?;
    let rest = rest
        .strip_prefix("sync review round ")
        .or_else(|| rest.strip_prefix("review round "))?;
    let (round, rest) = rest.split_once(' ')?;
    let (source, rest) = match rest.strip_prefix('(') {
        Some(r) => {
            let (src, after) = r.split_once(')')?;
            (src, after.trim_start())
        }
        None => ("?", rest),
    };
    let rest = rest.strip_prefix("verdict ")?;
    let (verdict, count) = match rest.split_once(", ") {
        Some((v, c)) => (v, c.strip_suffix(" blockers").unwrap_or("?")),
        None => (rest, "?"),
    };
    Some(format!(
        "round {round} ({source}): {}, {count} blockers",
        verdict.to_lowercase()
    ))
}

/// An evidence part read from a file in the job folder. A missing file gives no part.
pub(crate) fn part_from_file(dir: &Path, file: &str, title: &str) -> Option<ParkPart> {
    let text = std::fs::read_to_string(dir.join(file)).ok()?;
    Some(ParkPart::new(title, file, &text))
}

/// The evidence list, or one `Why it stopped` part with the reason when it is empty.
pub(crate) fn evidence_or_reason(parts: Vec<ParkPart>, reason: &str) -> Vec<ParkPart> {
    // No park keeps an empty evidence list.
    if parts.is_empty() {
        vec![ParkPart::new("Why it stopped", "driver", reason)]
    } else {
        parts
    }
}

/// Removes `park.json` from `dir`. A missing file is fine, any other error is logged.
fn remove_record(dir: &Path) {
    let path = dir.join(factory_core::PARK_FILE);
    if let Err(err) = std::fs::remove_file(&path) {
        if err.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(event = "park.record_error", path = %path.display(), msg = %format!("park record could not be removed: {err}"));
        }
    }
}

/// Replaces `park.json` in `dir`. The old record goes first, so a failed write leaves none behind.
pub(crate) fn write_record(dir: &Path, record: &ParkRecord) {
    remove_record(dir);
    // A job folder that cannot be written must not stop the park, so a failure is only logged.
    if let Err(err) = record.write(dir) {
        tracing::warn!(event = "park.record_error", dir = %dir.display(), msg = %format!("park record could not be written: {err}"));
    }
}

/// Runs the park writes in order: clear, board update, record, ruling.
/// The clear step removes the record of an earlier park first. It stops at the first error.
/// The board update holds the park fields and the stage move in one save. The record is written only
/// after it succeeds, and stays when the ruling fails.
pub(crate) fn in_park_order(
    clear: impl FnOnce(),
    update: impl FnOnce() -> Result<(), EngineError>,
    record: impl FnOnce(),
    ruling: impl FnOnce() -> Result<(), EngineError>,
) -> Result<(), EngineError> {
    clear();
    update()?;
    record();
    ruling()
}

/// The Risk part for a job diff that could not be read.
fn risk_unknown_part(err: &EngineError) -> ParkPart {
    ParkPart::new(
        "Risk",
        "driver",
        &format!("unknown: the job diff could not be read ({err})"),
    )
}

/// The review part, then the risk part: from `risk` when the paths were read, else the unknown part.
fn lead_parts_from(
    paths: Result<Vec<String>, EngineError>,
    review: Option<ParkPart>,
    risk: impl FnOnce(&[String]) -> Option<ParkPart>,
) -> Vec<ParkPart> {
    let mut parts: Vec<ParkPart> = review.into_iter().collect();
    match paths {
        Ok(paths) => parts.extend(risk(&paths)),
        Err(err) => parts.push(risk_unknown_part(&err)),
    }
    parts
}

/// The kind, reason and Checks note of a risky park after a sync, from the final checks.
/// Passing checks keep the risky kind. A failing run parks as checks-failed. Checks that could not run
/// keep the risky kind and give a note for the Checks part.
fn sync_park_choice(
    checks: &Result<factory_checks::ChecksReport, EngineError>,
    reason: &str,
) -> (ParkKind, String, Option<String>) {
    match checks {
        Ok(report) if report.all_passed() => (ParkKind::RiskyDiff, reason.to_string(), None),
        Ok(_) => (
            ParkKind::ChecksFailed,
            "final checks failed after sync".to_string(),
            None,
        ),
        Err(err) => (
            ParkKind::RiskyDiff,
            reason.to_string(),
            Some(format!("final checks could not run: {err}")),
        ),
    }
}

/// The reason a sync park reports. A park that was written gives its own reason, because the final
/// checks can change it. A park that failed keeps `text` and names the error.
pub(crate) fn sync_park_text(parked: Result<StageOutcome, EngineError>, text: &str) -> String {
    match parked {
        Ok(StageOutcome::NeedsHuman(reason)) => reason,
        Ok(_) => text.to_string(),
        Err(e) => format!("{text} (the park card could not be written: {e})"),
    }
}

impl Engine<'_> {
    /// Parks a job after a sync that needs a human. It runs the final checks again, so the card carries
    /// Review, Risk, Rounds, Changed files and Checks. A failing check parks as checks-failed with no fix round.
    pub(crate) fn park_after_sync(&self, reason: &str) -> Result<StageOutcome, EngineError> {
        let checks = self.final_checks();
        let (kind, reason, note) = sync_park_choice(&checks, reason);
        let mut parts = self.lead_parts_for_card();
        parts.extend(self.rounds_part());
        parts.extend(self.stat_part());
        match note {
            Some(note) => parts.push(ParkPart::new("Checks", "driver", &note)),
            None => parts.extend(part_from_file(&self.job_dir, "checks.md", "Checks")),
        }
        self.park_with(kind, reason, parts)
    }

    /// Carries a user's approval over a sync that left the job's change identical. The final
    /// checks run on the exact head, and a failure there parks or starts a fix round as usual.
    /// It writes the user's records and never an automatic approve.
    pub(crate) fn carry_approval(&self, files: usize) -> Result<StageOutcome, EngineError> {
        if let Some(outcome) = self.final_gate()? {
            return Ok(outcome);
        }
        self.set_stage(Stage::Approve, None, false)?;
        let text = format!("approval carried over after sync: same {files} files, same contents");
        self.ruling(&text)?;
        self.gate_approve(GateResult::Pass, &text, ApprovedBy::User);
        tracing::info!(event = "merge.approval_carried", job = %self.job_id, files);
        Ok(StageOutcome::Advanced(Stage::Approve))
    }

    /// Records why the job parks, then parks it. Writing `park.json` is best effort.
    pub(crate) fn park_with(
        &self,
        kind: ParkKind,
        reason: String,
        parts: Vec<ParkPart>,
    ) -> Result<StageOutcome, EngineError> {
        self.park_with_resume(kind, reason, parts, kind.resume())
    }

    /// Parks like `park_with`, and records the stage `factory retry` resumes at.
    pub(crate) fn park_with_resume(
        &self,
        kind: ParkKind,
        reason: String,
        parts: Vec<ParkPart>,
        resume: Option<ResumeAt>,
    ) -> Result<StageOutcome, EngineError> {
        self.park_with_target(kind, reason, parts, resume, GateTarget::FromKind)
    }

    /// Parks like `park_with_resume`, and writes the fail line under the gate `target` names.
    pub(crate) fn park_with_target(
        &self,
        kind: ParkKind,
        reason: String,
        parts: Vec<ParkPart>,
        resume: Option<ResumeAt>,
        target: GateTarget,
    ) -> Result<StageOutcome, EngineError> {
        // A park must still happen when the board cannot be read, so a missing job falls back to round 1.
        let job = self.job().ok();
        let round = job.as_ref().map_or(1, |j| j.round);
        let review_missing = job.as_ref().is_some_and(|j| j.review_missing);
        let stage_before = job.as_ref().map(|j| j.stage);
        let at = now_whole_secs();
        let parts = evidence_or_reason(parts, &reason);
        let mut record = ParkRecord::new(kind, &reason, &self.job_id, round, at, parts);
        // A park that offers approve says so when the review has not run, because a plain approve is refused.
        record.verdict = job
            .as_ref()
            .and_then(|j| j.last_review.as_ref())
            .map(|r| r.verdict.clone());
        record.resume = resume;
        record.next = next_with_resume(
            kind,
            &self.job_id,
            review_missing,
            record.verdict.as_deref(),
            resume,
        );
        if kind == ParkKind::NothingChanged && job.as_ref().is_some_and(|j| self.was_rewritten(j)) {
            record
                .next
                .insert(0, format!("factory sync {}", self.job_id));
        }
        if self.is_risky() {
            record.risky = Some(true);
        }
        let summary = park_summary(&reason, &record.parts);
        in_park_order(
            || remove_record(&self.job_dir),
            || {
                self.update(|j| {
                    j.park_kind = Some(kind.as_str().to_string());
                    j.park_resume = resume;
                    j.park_at = Some(at);
                    j.park_summary = Some(summary);
                    set_stage_logged(j, Stage::NeedsHuman, Some(&reason), false, now())
                })?;
                log_park(&self.job_id, &reason);
                Ok(())
            },
            || {
                write_record(&self.job_dir, &record);
                // The gate lines follow the record, so a ruling error does not drop them.
                let mut lines = Vec::new();
                if let Some((key, result)) = fail_key(kind, stage_before, target) {
                    lines.push((key, result, reason.as_str()));
                }
                if offers_approve(&record.next) {
                    lines.push((GateKey::Approve, GateResult::Waiting, reason.as_str()));
                }
                self.gate_lines(&lines);
            },
            || self.ruling(&format!("needs-human, {reason}")),
        )?;
        Ok(StageOutcome::NeedsHuman(reason))
    }

    /// True when the reviewed head is no longer on the job branch. A branch that cannot be read counts as not rewritten.
    fn was_rewritten(&self, job: &crate::ports::JobView) -> bool {
        let Some(head) = job.head.as_deref() else {
            return false;
        };
        self.repo
            .tip(&job.branch)
            .and_then(|tip| self.repo.is_ancestor(head, &tip))
            .is_ok_and(|ancestor| !ancestor)
    }

    /// Evidence for a park the decision step chose. Anything that cannot be read is left out.
    pub(crate) fn decision_parts(&self, kind: ParkKind, reason: &str) -> Vec<ParkPart> {
        // The changed paths are read only by the kinds that lead with Review and Risk.
        let lead = || self.lead_parts_for_card();
        match kind {
            ParkKind::ChecksFailed => part_from_file(&self.job_dir, "checks.md", "Checks")
                .into_iter()
                .collect(),
            ParkKind::ChangesRemain => {
                let mut parts = lead();
                parts.extend(self.rounds_part());
                parts.extend(self.stat_part());
                parts
            }
            ParkKind::RiskyDiff => {
                let mut parts = lead();
                if parts.is_empty() {
                    parts.push(ParkPart::new("Why it stopped", "driver", reason));
                }
                parts.extend(self.rounds_part());
                parts.extend(self.stat_part());
                parts
            }
            ParkKind::DiffTooLarge => {
                let mut parts = vec![ParkPart::new("Why it stopped", "driver", reason)];
                parts.extend(self.stat_part());
                parts
            }
            ParkKind::NoChecks | ParkKind::NoTests => {
                let mut parts = lead();
                parts.extend(part_from_file(&self.job_dir, "checks.md", "Checks"));
                parts.push(ParkPart::new("Why it stopped", "driver", reason));
                parts
            }
            ParkKind::ReviewFailed => {
                let mut parts = vec![ParkPart::new("Why it stopped", "driver", reason)];
                // A missing security agent stops the review before any run, so no review file is new.
                if reason.contains(&format!("{}.md not found", crate::specs::SECURITY_AGENT)) {
                    return parts;
                }
                // The review file of this round holds each failed role's `run failed (...)` line.
                if let Ok(job) = self.job() {
                    let current = job.last_review.filter(|l| l.round == job.round);
                    if let Some((last, path)) =
                        current.and_then(|l| l.path_in(&self.job_dir).map(|p| (l, p)))
                    {
                        if let Ok(text) = std::fs::read_to_string(&path) {
                            parts.push(ParkPart::new("Review reply", &last.file, &text));
                        }
                    }
                }
                parts
            }
            ParkKind::BudgetStopped => {
                let text = format!(
                    "{} weighted tokens used against a budget of {}",
                    self.job_weighted_tokens(),
                    self.config.budget_weighted
                );
                vec![ParkPart::new("Budget", "board", &text)]
            }
            _ => Vec::new(),
        }
    }

    /// True when the whole job diff touches a risky path. A diff that cannot be read counts as not risky.
    pub(crate) fn is_risky(&self) -> bool {
        self.job_changed_paths()
            .is_ok_and(|p| self.risk(&p).is_risky())
    }

    /// The Review part, then the Risk part when the diff is risky.
    pub(crate) fn lead_parts(&self, paths: &[String]) -> Vec<ParkPart> {
        let mut parts: Vec<ParkPart> = self.review_part().into_iter().collect();
        parts.extend(self.risk_part(paths));
        parts
    }

    /// The lead parts of a card. A diff that cannot be read gives a `Risk` part that says so.
    pub(crate) fn lead_parts_for_card(&self) -> Vec<ParkPart> {
        lead_parts_from(self.job_changed_paths(), self.review_part(), |paths| {
            self.risk_part(paths)
        })
    }

    /// The last review: its verdict line first, then the open blockers.
    pub(crate) fn review_part(&self) -> Option<ParkPart> {
        let last = self.job().ok()?.last_review?;
        let head = format!("verdict {}, round {}", last.verdict, last.round);
        let reply = last
            .path_in(&self.job_dir)
            .and_then(|path| std::fs::read_to_string(path).ok());
        let text = match reply {
            Some(reply) if last.verdict == "approve" => {
                let open = open_blockers(&reply);
                if open.is_empty() {
                    head
                } else {
                    format!("{head}\n{}", open.join("\n"))
                }
            }
            Some(reply) => format!("{head}\n{}", blocker_lines(&reply)),
            None => format!("verdict {}, findings file missing", last.verdict),
        };
        Some(ParkPart::new("Review", &last.file, &text))
    }

    /// The risky paths, and the ones fix rounds added after the first review. `None` when the diff is not risky.
    pub(crate) fn risk_part(&self, paths: &[String]) -> Option<ParkPart> {
        let risk = self.risk(paths);
        if !risk.is_risky() {
            return None;
        }
        let mut text = risk_summary(&risk.risky, &self.config);
        if let Ok(first) = std::fs::read_to_string(self.job_dir.join(RISKY_PATHS_FILE)) {
            let added: Vec<&str> = risk
                .risky
                .iter()
                .map(String::as_str)
                .filter(|p| !first.lines().any(|l| l == *p))
                .collect();
            if !added.is_empty() {
                text.push_str(&format!("\nadded by fix rounds: {}", added.join(", ")));
            }
        }
        // The check's ledger line repeats here, so the card says why the Cargo files stay risky.
        if let Some(note) = &risk.note {
            text.push('\n');
            text.push_str(note);
        }
        Some(ParkPart::new("Risk", "driver", &text))
    }

    /// One line per review round in the ledger.
    pub(crate) fn rounds_part(&self) -> Option<ParkPart> {
        let ledger = std::fs::read_to_string(self.job_dir.join("progress.md")).ok()?;
        let lines: Vec<String> = ledger.lines().filter_map(round_line).collect();
        if lines.is_empty() {
            return None;
        }
        Some(ParkPart::new("Rounds", "progress.md", &lines.join("\n")))
    }

    /// The `Changed files` part, when the diff stat can be made.
    fn stat_part(&self) -> Option<ParkPart> {
        let stat = self.diff_stat_text()?;
        Some(ParkPart::new("Changed files", "diff stat", &stat))
    }

    /// The `--stat` text of the whole job diff, or `None` when the diff cannot be made.
    fn diff_stat_text(&self) -> Option<String> {
        let job = self.job().ok()?;
        let (base, head) = (job.base?, job.head?);
        let base = self.range_start(&base, &head).ok()?;
        let files = self.repo.diff_to_files(&base, &head, &self.job_dir).ok()?;
        std::fs::read_to_string(files.stat).ok()
    }
}

/// Evidence for a builder that stopped: the stop reason, the error if any, and its last message.
pub(crate) fn builder_stop_parts(run: &factory_agent::AgentRun) -> Vec<ParkPart> {
    let mut text = format!("Stop reason: {}", run.stop_reason.as_str());
    if let Some(error) = &run.error {
        text.push_str(&format!("\nError: {error}"));
    }
    if !run.result_text.trim().is_empty() {
        text.push_str(&format!(
            "\n\nLast message from the builder:\n{}",
            run.result_text
        ));
    }
    vec![ParkPart::new("Builder stopped", "builder", &text)]
}

/// Evidence for a builder that reported BLOCKED or NEEDS_CONTEXT: the status, its text and the full reply.
pub(crate) fn builder_blocked_parts(
    status: &factory_core::BuilderStatus,
    run: &factory_agent::AgentRun,
) -> Vec<ParkPart> {
    let (label, why) = match status {
        factory_core::BuilderStatus::NeedsContext(why) => ("NEEDS_CONTEXT", why),
        factory_core::BuilderStatus::Blocked(why) => ("BLOCKED", why),
        _ => return Vec::new(),
    };
    let mut text = format!("Status: {label}\nReason: {why}");
    if !run.result_text.trim().is_empty() {
        text.push_str(&format!(
            "\n\nLast message from the builder:\n{}",
            run.result_text
        ));
    }
    vec![ParkPart::new("Builder blocked", "builder", &text)]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    type Order = std::cell::RefCell<Vec<&'static str>>;

    fn step(order: &Order, name: &'static str) -> Result<(), EngineError> {
        order.borrow_mut().push(name);
        Ok(())
    }

    #[test]
    fn park_steps_run_clear_then_update_then_record_then_ruling() {
        let order = Order::default();
        in_park_order(
            || order.borrow_mut().push("clear"),
            || step(&order, "update"),
            || order.borrow_mut().push("record"),
            || step(&order, "ruling"),
        )
        .expect("parked");
        assert_eq!(*order.borrow(), vec!["clear", "update", "record", "ruling"]);
    }

    #[test]
    fn a_failed_board_update_leaves_no_park_record() {
        let order = Order::default();
        let err = in_park_order(
            || {},
            || Err(EngineError::Msg("board locked".into())),
            || order.borrow_mut().push("record"),
            || step(&order, "ruling"),
        )
        .expect_err("update failed");
        assert_eq!(err.to_string(), "board locked");
        assert!(order.borrow().is_empty());
    }

    #[test]
    fn a_failed_ruling_leaves_the_park_record() {
        let order = Order::default();
        let err = in_park_order(
            || {},
            || step(&order, "update"),
            || order.borrow_mut().push("record"),
            || Err(EngineError::Msg("ledger locked".into())),
        )
        .expect_err("ruling failed");
        assert_eq!(err.to_string(), "ledger locked");
        assert_eq!(*order.borrow(), vec!["update", "record"]);
    }

    #[test]
    fn an_unreadable_diff_gets_a_risk_unknown_part() {
        let review = Some(ParkPart::new(
            "Review",
            "review-code-r1.md",
            "verdict approve, round 1",
        ));
        let err = EngineError::Msg("job has no head".into());
        let parts = lead_parts_from(Err(err), review, |_| None);
        let titles: Vec<&str> = parts.iter().map(|p| p.title.as_str()).collect();
        assert_eq!(titles, vec!["Review", "Risk"]);
        assert_eq!(parts[1].source, "driver");
        assert_eq!(
            parts[1].text,
            "unknown: the job diff could not be read (job has no head)"
        );
    }

    #[test]
    fn sync_park_text_uses_the_park_reason() {
        let parked = Ok(StageOutcome::NeedsHuman(
            "final checks failed after sync".into(),
        ));
        assert_eq!(
            sync_park_text(parked, "after sync: risky diff"),
            "final checks failed after sync"
        );
    }

    #[test]
    fn sync_park_text_keeps_the_text_for_other_outcomes() {
        let parked = Ok(StageOutcome::Advanced(factory_core::Stage::Review));
        assert_eq!(
            sync_park_text(parked, "after sync: risky diff"),
            "after sync: risky diff"
        );
    }

    #[test]
    fn a_failed_sync_park_keeps_the_risky_text_and_names_the_error() {
        let parked = Err(EngineError::Msg("board locked".into()));
        assert_eq!(
            sync_park_text(parked, "after sync: risky diff"),
            "after sync: risky diff (the park card could not be written: board locked)"
        );
    }

    fn report(passed: bool) -> factory_checks::ChecksReport {
        factory_checks::ChecksReport {
            results: vec![factory_checks::CheckResult {
                command: "cargo check".into(),
                passed,
                summary: if passed { "ok".into() } else { "exit 1".into() },
                tail: String::new(),
            }],
        }
    }

    #[test]
    fn passing_final_checks_keep_the_risky_kind() {
        let (kind, reason, note) =
            sync_park_choice(&Ok(report(true)), "after sync: risky diff: a.rs");
        assert_eq!(kind, ParkKind::RiskyDiff);
        assert_eq!(reason, "after sync: risky diff: a.rs");
        assert_eq!(note, None);
    }

    #[test]
    fn failing_final_checks_park_as_checks_failed() {
        let (kind, reason, note) =
            sync_park_choice(&Ok(report(false)), "after sync: risky diff: a.rs");
        assert_eq!(kind, ParkKind::ChecksFailed);
        assert_eq!(reason, "final checks failed after sync");
        assert_eq!(note, None);
    }

    #[test]
    fn final_checks_that_cannot_run_keep_the_risky_kind_and_say_why() {
        let err: Result<factory_checks::ChecksReport, EngineError> =
            Err(EngineError::Check("no worktree".into()));
        let (kind, reason, note) = sync_park_choice(&err, "after sync: risky diff: a.rs");
        assert_eq!(kind, ParkKind::RiskyDiff);
        assert_eq!(reason, "after sync: risky diff: a.rs");
        assert_eq!(
            note.as_deref(),
            Some("final checks could not run: checks: no worktree")
        );
    }

    #[test]
    fn a_readable_diff_keeps_the_lead_parts() {
        let review = Some(ParkPart::new("Review", "r.md", "verdict approve, round 1"));
        let parts = lead_parts_from(Ok(vec!["a.rs".to_string()]), review, |paths| {
            assert_eq!(paths, ["a.rs"]);
            Some(ParkPart::new("Risk", "driver", "risky: a.rs"))
        });
        let titles: Vec<&str> = parts.iter().map(|p| p.title.as_str()).collect();
        assert_eq!(titles, vec!["Review", "Risk"]);
        assert_eq!(parts[1].text, "risky: a.rs");
    }

    /// Runs `body` with an engine whose board file does not exist, so every board read and write fails.
    fn with_unreadable_board(body: impl FnOnce(&Engine, &Path)) {
        with_engine(|_| {}, |engine, job_dir, _| body(engine, job_dir));
    }

    /// Runs `body` with an engine whose board holds job `001` at `stage`. `body` gets the board path.
    fn with_board_job(stage: Stage, body: impl FnOnce(&Engine, &Path)) {
        with_engine(
            |board_path| {
                let mut job = factory_core::Job::new("001", "job", "s", "2026-11-22", "f", 1.0);
                job.set_stage(stage, None, true, 1.0).expect("stage");
                crate::BoardStore::new(board_path, std::time::Duration::from_secs(1))
                    .update(|board| {
                        board.jobs.push(job);
                        Ok(())
                    })
                    .expect("save board");
            },
            |engine, _, board_path| body(engine, board_path),
        );
    }

    /// Builds an engine in a temp repo. `seed` runs on the board path first, then `body` gets the
    /// job folder and the board path.
    pub(crate) fn with_engine(seed: impl FnOnce(&Path), body: impl FnOnce(&Engine, &Path, &Path)) {
        // Unit tests skip the real disk check.
        let config = factory_core::Config {
            min_free_disk_mb: 0,
            ..factory_core::Config::default()
        };
        with_engine_config(config, seed, body);
    }

    /// Like `with_engine`, with the given config.
    pub(crate) fn with_engine_config(
        config: factory_core::Config,
        seed: impl FnOnce(&Path),
        body: impl FnOnce(&Engine, &Path, &Path),
    ) {
        let dir = tempfile::tempdir().expect("temp dir");
        let board_path = dir.path().join("board.json");
        seed(&board_path);
        let git = git2::Repository::init(dir.path()).expect("init repo");
        // The user's global git config may turn signing on.
        git.config()
            .expect("config")
            .set_bool("commit.gpgsign", false)
            .expect("gpgsign");
        let repo = factory_git::Repo::open(dir.path()).expect("open repo");
        let runner = factory_agent::FakeRunner::new(Vec::new());
        let events = factory_agent::EventSink::new(dir.path().join("events.jsonl"), "001");
        let job_dir = dir.path().join("job");
        std::fs::create_dir(&job_dir).expect("job dir");
        let engine = Engine::new(
            board_path.clone(),
            job_dir.clone(),
            "001".to_string(),
            job_dir.join("plan.md"),
            &repo,
            &runner,
            config,
            &events,
        )
        .expect("engine");
        body(&engine, &job_dir, &board_path);
    }

    #[test]
    fn a_refused_stage_move_saves_no_park_fields() {
        // A merged job cannot move to needs-human without force, so the one update fails as a whole.
        with_board_job(Stage::Merged, |engine, board_path| {
            engine
                .park_with(ParkKind::Other, "test park".to_string(), Vec::new())
                .expect_err("the move is refused");
            let board = crate::BoardStore::new(board_path, std::time::Duration::from_secs(1))
                .load()
                .expect("board");
            let job = board.find("001").expect("job");
            assert_eq!(job.stage, Stage::Merged);
            assert_eq!(job.park_kind, None);
            assert_eq!(job.park_summary, None);
            assert_eq!(job.park_at, None);
        });
    }

    #[test]
    fn a_builder_stop_with_an_unreadable_diff_gets_a_risk_unknown_part() {
        with_unreadable_board(|engine, _| {
            let parts = engine.nothing_changed_parts(Some("review"), None);
            let risk = parts.iter().find(|p| p.title == "Risk").expect("Risk part");
            assert!(
                risk.text
                    .starts_with("unknown: the job diff could not be read"),
                "{}",
                risk.text
            );
        });
    }

    #[test]
    fn a_failed_park_write_removes_the_record_of_an_earlier_park() {
        with_unreadable_board(|engine, job_dir| {
            let first = ParkRecord::new(ParkKind::ChecksFailed, "first", "001", 1, 7, Vec::new());
            write_record(job_dir, &first);
            assert!(job_dir.join(factory_core::PARK_FILE).exists());
            engine
                .park_with(ParkKind::Other, "second".to_string(), Vec::new())
                .expect_err("the park fails");
            assert!(!job_dir.join(factory_core::PARK_FILE).exists());
        });
    }

    #[test]
    fn round_line_renders_round_sync_and_old_lines() {
        assert_eq!(
            round_line("Ruling: sync review round 1 (sync) verdict Approve, 0 blockers"),
            Some("round 1 (sync): approve, 0 blockers".to_string())
        );
        assert_eq!(
            round_line("Ruling: review round 2 (rework) verdict Changes, 3 blockers"),
            Some("round 2 (rework): changes, 3 blockers".to_string())
        );
        assert_eq!(
            round_line("Ruling: review round 2 verdict Changes"),
            Some("round 2 (?): changes, ? blockers".to_string())
        );
        assert_eq!(round_line("Task 1: complete"), None);
    }

    #[test]
    fn builder_stop_parts_carry_the_stop_reason_and_the_last_message() {
        let mut run = factory_agent::AgentRun::failed("boom");
        run.result_text = "I could not find the file.".to_string();
        run.stop_reason = factory_agent::StopReason::TurnLimit;
        let parts = builder_stop_parts(&run);
        assert_eq!(parts.len(), 1);
        assert!(parts[0].text.contains("turn-limit"), "{}", parts[0].text);
        assert!(
            parts[0].text.contains("I could not find the file."),
            "{}",
            parts[0].text
        );
    }

    #[test]
    fn builder_stop_parts_without_a_message_still_name_the_reason() {
        let run = factory_agent::AgentRun::failed("boom");
        let parts = builder_stop_parts(&run);
        assert!(parts[0].text.contains("failed"), "{}", parts[0].text);
        assert!(parts[0].text.contains("boom"), "{}", parts[0].text);
    }

    #[test]
    fn blocker_lines_keeps_only_the_blockers() {
        let text = "Summary line\n[blocker] src/a.rs:1 wrong\n[minor] nit\n[blocker] src/b.rs:2 bad\nVERDICT: CHANGES";
        assert_eq!(
            blocker_lines(text),
            "[blocker] src/a.rs:1 wrong\n[blocker] src/b.rs:2 bad"
        );
    }

    #[test]
    fn blocker_lines_falls_back_to_the_whole_reply() {
        let text = "Please rework this\nVERDICT: CHANGES";
        assert_eq!(blocker_lines(text), text);
    }

    #[test]
    fn part_from_file_reads_the_file_and_skips_a_missing_one(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("checks.md"), "FAIL cargo check")?;
        let p = part_from_file(dir.path(), "checks.md", "Checks");
        assert_eq!(p.map(|p| p.text), Some("FAIL cargo check".to_string()));
        assert!(part_from_file(dir.path(), "missing.md", "Nope").is_none());
        Ok(())
    }

    #[test]
    fn a_failed_write_never_leaves_the_old_record_behind() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let old = ParkRecord::new(ParkKind::Other, "old park", "job", 1, 1, Vec::new());
        old.write(dir.path())?;
        assert!(dir.path().join(factory_core::PARK_FILE).exists());
        // A directory in the temp file's place makes the new write fail.
        let tmp = dir.path().join(format!(
            ".{}.{}.tmp",
            factory_core::PARK_FILE,
            std::process::id()
        ));
        std::fs::create_dir(&tmp)?;
        let new = ParkRecord::new(ParkKind::ChecksFailed, "new park", "job", 2, 2, Vec::new());
        write_record(dir.path(), &new);
        assert!(!dir.path().join(factory_core::PARK_FILE).exists());
        assert!(ParkRecord::read(dir.path()).is_none());
        Ok(())
    }
}
