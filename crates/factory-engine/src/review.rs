use std::path::PathBuf;

use factory_checks::ChecksReport;
use factory_core::gate_record::{ApprovedBy, GateKey, GateResult};
use factory_core::{
    budget_state, combine_verdicts, open_blockers, parse_verdict, Config, DiffClass, LastReview,
    ParkKind, ResumeAt, ReviewState, Stage, Verdict, REVIEW_ROLES,
};
use factory_git::GitError;

use crate::cargo_risk::risky_paths;
use crate::decide::{decide, risk_summary, DecideInput, Decision};
use crate::ports::{git_err, io_err, short_sha, JobView};
use crate::specs::{ReviewerExtra, SECURITY_AGENT};
use crate::tasks::{plan_outline, review_focus};
use crate::{Engine, EngineError, StageOutcome};

/// Which run a review belongs to. A sync or rebase review keeps its own file next to the round review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewRun {
    Round,
    Sync,
    /// The whole branch after a rewrite outside the factory. It never skips the security role.
    Rebase,
}

pub struct ReviewOutcome {
    pub verdict: Verdict,
    pub review_path: PathBuf,
    pub decision: Decision,
    /// Where a retry of a review-failed park starts. `None` for every other decision.
    pub resume: Option<ResumeAt>,
}

/// The resume stage of a review-failed park for this kind of run.
fn failed_resume(run_kind: ReviewRun) -> ResumeAt {
    match run_kind {
        ReviewRun::Round => ResumeAt::Review,
        ReviewRun::Sync | ReviewRun::Rebase => ResumeAt::Rereview,
    }
}

impl Engine<'_> {
    /// The ledger lines the builder path wrote, `Ruling: builder task N...`, without the `Ruling: ` prefix.
    pub(crate) fn builder_notes(&self) -> Vec<String> {
        let text = std::fs::read_to_string(self.job_dir.join("progress.md")).unwrap_or_default();
        text.lines()
            .filter(|l| l.starts_with("Ruling: builder task "))
            .filter_map(|l| l.strip_prefix("Ruling: "))
            .map(str::to_string)
            .collect()
    }

    /// Writes the diff files, runs the reviewer once, saves its reply and decides.
    pub fn review_stage(&self) -> Result<ReviewOutcome, EngineError> {
        self.review_stage_as(ReviewRun::Round)
    }

    /// Like `review_stage`, and a sync run saves `review-code-r{round}-sync{n}.md` instead.
    pub fn review_stage_as(&self, run_kind: ReviewRun) -> Result<ReviewOutcome, EngineError> {
        let job = self.job()?;
        let base = job
            .base
            .clone()
            .ok_or_else(|| EngineError::Msg("job has no base".into()))?;
        let head = job
            .head
            .clone()
            .ok_or_else(|| EngineError::Msg("job has no head".into()))?;
        // The reviewer sees the work since the last review that every role judged. Risk and size judge the whole job diff.
        // A review with no floor covers the whole branch, so it starts at the merge base with main.
        let whole_base = self.range_start(&base, &head)?;
        // A round whose builder changed nothing has no new work, so its review covers the whole branch.
        let no_change = run_kind == ReviewRun::Round && job.no_change_round == Some(job.round);
        let round_base = if no_change {
            whole_base.clone()
        } else {
            self.review_start(&job, &whole_base, &head)?
        };
        // A range that starts before the previous round's head holds rounds no reviewer judged.
        let wider = run_kind == ReviewRun::Round
            && job.round > 1
            && !no_change
            && job.prev_head.as_deref() != Some(round_base.as_str());
        // The file names carry both short shas, so the round diff and the whole diff never overwrite each other.
        let round_diff = self
            .repo
            .diff_to_files(&round_base, &head, &self.job_dir)
            .map_err(git_err)?;
        let whole = self
            .repo
            .diff_to_files(&whole_base, &head, &self.job_dir)
            .map_err(git_err)?;
        let paths = self.job_changed_paths()?;

        let cwd = self.worktree()?;
        let plan = std::fs::read_to_string(&self.plan_file).unwrap_or_default();
        let tests = self.added_tests(&whole_base, &head)?;
        let no_tests = crate::checks_stage::no_tests_added(&paths, &tests, &self.config);
        let extra = ReviewerExtra {
            focus: review_focus(&plan),
            notes: self.builder_notes(),
            plan_outline: plan_outline(&plan),
            no_tests,
            no_change,
            wider,
        };
        let risk = self.risk(&paths);
        let class = risk.class;
        let risky = risk.is_risky();
        // The first review of a risky job records every path that matched `risk_paths`, even the Cargo files the
        // lock check cleared, so a park can name only the paths that fix rounds added.
        let first_risky = self.job_dir.join(crate::park::RISKY_PATHS_FILE);
        if risky && !first_risky.exists() {
            // Like the other evidence files, this one is best effort and never stops the review.
            let listed = risky_paths(&paths, &self.config);
            let _ = std::fs::write(&first_risky, listed.join("\n") + "\n");
        }
        let (risk_result, risk_detail) = risk_line(risky, &risk.risky, risk.note.as_deref());
        self.gate(GateKey::Risk, risk_result, &risk_detail);
        let round_lines = round_diff.changed_lines();
        let job_model = self.job_model();
        let model = job_model
            .clone()
            .unwrap_or_else(|| self.reviewer_model_for(round_lines, risky).to_string());
        if job_model.is_some() {
            self.ruling(&format!("review model: {model} (job model)"))?;
        } else if model != self.config.reviewer_model {
            let reason = if risky {
                "risky diff".to_string()
            } else {
                format!(
                    "{round_lines} changed lines, over {}",
                    self.config.reviewer_large_over_lines
                )
            };
            self.ruling(&format!("review model: {model} ({reason})"))?;
        }
        // Size alone gives the security reviewer the normal model unless the project asks otherwise.
        let security_model = if job_model.is_some() || risky || self.config.security_large_on_size {
            model.clone()
        } else {
            self.config.reviewer_model.clone()
        };
        let review_path = match run_kind {
            ReviewRun::Round => self.job_dir.join(format!("review-code-r{}.md", job.round)),
            ReviewRun::Sync => {
                let k = next_sync_number(&self.job_dir, job.round)?;
                self.job_dir
                    .join(format!("review-code-r{}-sync{k}.md", job.round))
            }
            ReviewRun::Rebase => self
                .job_dir
                .join(format!("review-code-r{}-rebase.md", job.round)),
        };
        let file = review_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();

        // A sync review runs the code reviewer only. A round or rebase runs every role the job holds.
        let mut to_run: Vec<&'static str> = Vec::new();
        let mut skipped: Vec<&'static str> = Vec::new();
        for role in REVIEW_ROLES {
            let held =
                role == "code" || (run_kind != ReviewRun::Sync && job.reviews.contains_key(role));
            if !held {
                continue;
            }
            if role == "security"
                && run_kind != ReviewRun::Rebase
                && security_skippable(&paths, class)
            {
                self.update(|j| {
                    j.set_review(role, ReviewState::Skipped);
                    Ok(())
                })?;
                self.ruling("security review skipped, docs-only round")?;
                skipped.push(role);
            } else {
                to_run.push(role);
            }
        }
        if to_run.contains(&"security") && !self.has_security_agent()? {
            let reason = format!("{SECURITY_AGENT}.md not found");
            self.ruling(&format!("parked, {reason}"))?;
            self.gate(GateKey::Review, GateResult::Fail, "security agent missing");
            return Ok(ReviewOutcome {
                verdict: Verdict::Missing,
                review_path,
                decision: Decision::NeedsHuman {
                    kind: ParkKind::ReviewFailed,
                    reason,
                },
                resume: Some(failed_resume(run_kind)),
            });
        }
        if to_run.contains(&"security") && security_model != model {
            self.ruling(&format!(
                "security review model: {security_model} (size only, security_large_on_size is off)"
            ))?;
        }

        let multi = to_run.len() > 1;
        let mut parts: Vec<RolePart> = Vec::new();
        let mut verdicts: Vec<Verdict> = Vec::new();
        let mut role_failed = false;
        let mut specs = Vec::with_capacity(to_run.len());
        for role in &to_run {
            let role = *role;
            let spec = if role == "security" {
                self.security_spec_with_model(
                    &cwd,
                    &round_diff.diff,
                    &round_diff.names,
                    job.round,
                    &extra,
                    &security_model,
                )
            } else {
                self.reviewer_spec_with_model(
                    &cwd,
                    &round_diff.diff,
                    &round_diff.names,
                    job.round,
                    &self.config.reviewer_rules,
                    &extra,
                    &model,
                )
            };
            self.update(|j| {
                j.set_review(role, ReviewState::Running);
                Ok(())
            })?;
            specs.push(spec);
        }
        self.gate(GateKey::Review, GateResult::Running, &to_run.join(", "));
        let runs = self.run_agents(specs)?;
        for (role, run) in to_run.into_iter().zip(runs) {
            if multi {
                // The round and run suffix of the review file name, such as `r1-rebase`.
                let stem = file
                    .trim_start_matches("review-code-")
                    .trim_end_matches(".md");
                let raw = self.job_dir.join(format!("review-{role}-{stem}.raw.md"));
                std::fs::write(raw, &run.result_text).map_err(io_err)?;
            }
            // A failed or stalled run is an environment problem, so its text carries the error.
            // A reply that holds a verdict is never a failure, even when the run ended badly.
            let parsed = parse_verdict(&run.result_text);
            let failed = matches!(
                run.stop_reason,
                factory_agent::StopReason::Failed | factory_agent::StopReason::Stalled
            ) && parsed == Verdict::Missing;
            role_failed |= failed;
            let role_text = if failed {
                format!(
                    "run failed ({}): {}\n{}",
                    run.stop_reason.as_str(),
                    run.error.as_deref().unwrap_or("no error text"),
                    run.result_text
                )
            } else {
                run.result_text.clone()
            };
            let role_verdict = if run.stop_reason == factory_agent::StopReason::Done
                || matches!(
                    run.stop_reason,
                    factory_agent::StopReason::Failed | factory_agent::StopReason::Stalled
                ) {
                parsed
            } else {
                Verdict::Missing
            };
            let state = if failed {
                ReviewState::Failed
            } else if role_verdict == Verdict::Approve {
                ReviewState::Pass
            } else {
                ReviewState::Changes
            };
            self.update(|j| {
                j.set_review(role, state);
                Ok(())
            })?;
            verdicts.push(role_verdict);
            parts.push(RolePart {
                role,
                text: role_text,
                verdict: role_verdict,
                failed,
            });
        }
        let verdict = combine_verdicts(&verdicts);
        let text = match parts.as_slice() {
            [only] => only.text.clone(),
            _ => merge_replies(&parts, verdict),
        };
        std::fs::write(&review_path, &text).map_err(io_err)?;
        let blockers = open_blockers(&text).len() as u32;
        // A review that counted covers the whole job, so the gate says how much it read.
        let counted = !verdicts.contains(&Verdict::Missing);
        let covered = counted.then(|| whole.changed_lines());
        let (review_result, review_detail) =
            review_line(&parts, &skipped, blockers, covered, &file);
        self.gate(GateKey::Review, review_result, &review_detail);
        let source = match run_kind {
            ReviewRun::Round => job.fix_source.clone().unwrap_or_else(|| "build".into()),
            ReviewRun::Sync => "sync".into(),
            ReviewRun::Rebase => "rebase".into(),
        };
        let label = match run_kind {
            ReviewRun::Round => "review",
            ReviewRun::Sync => "sync review",
            ReviewRun::Rebase => "rebase review",
        };
        let last = LastReview {
            round: job.round,
            verdict: verdict.as_word().into(),
            blockers,
            file,
            source: source.clone(),
        };
        self.update(|j| {
            j.last_review = Some(last.clone());
            if counted {
                j.reviewed_head = Some(head.clone());
            }
            Ok(())
        })?;
        self.ruling(&format!(
            "{label} round {} ({source}) verdict {verdict:?}, {blockers} blockers",
            job.round
        ))?;
        // The range has its own line, because the park card parses the end of the review line.
        self.ruling(&format!(
            "review range round {}: {}..{}",
            job.round,
            short_sha(&round_base),
            short_sha(&head)
        ))?;

        let checks_ok = self.latest_checks_ok()?;
        let used = self.job_weighted_tokens();
        let input = DecideInput {
            checks_ok,
            verdict: &verdict,
            class,
            risky_summary: risk_reason(&risk.risky, risk.note.as_deref(), &self.config),
            diff_lines: whole.changed_lines(),
            diff_cap: self.config.diff_cap_lines as usize,
            budget: budget_state(used, self.config.budget_weighted),
            round: job.round,
            fix_rounds: self.config.fix_rounds_for(risky),
            rework_base: job.rework_base,
            role_failed,
        };
        let decision = decide(&input);
        // A stopped budget parks, and that park writes the fail line.
        if let Some((result, detail)) = budget_line(input.budget, used, self.config.budget_weighted)
        {
            self.gate(GateKey::Budget, result, &detail);
        }
        let choice = match &decision {
            Decision::AutoMerge => "merge",
            Decision::FixRound => "fix",
            Decision::NeedsHuman { .. } => "needs-human",
        };
        tracing::info!(
            event = "decide",
            choice = choice,
            round = job.round,
            verdict = verdict.as_word(),
            risky = risky
        );
        let resume = match &decision {
            Decision::NeedsHuman {
                kind: ParkKind::ReviewFailed,
                ..
            } => Some(failed_resume(run_kind)),
            _ => None,
        };
        Ok(ReviewOutcome {
            verdict,
            review_path,
            decision,
            resume,
        })
    }

    /// Where this review's diff starts: the last head every role judged when it is an older
    /// ancestor of `head`, else `whole_base`. A commit that is gone from the repo counts as no ancestor.
    fn review_start(
        &self,
        job: &JobView,
        whole_base: &str,
        head: &str,
    ) -> Result<String, EngineError> {
        let Some(reviewed) = job.reviewed_head.as_deref().filter(|r| *r != head) else {
            return Ok(whole_base.to_string());
        };
        match self.repo.is_ancestor(reviewed, head) {
            Ok(true) => Ok(reviewed.to_string()),
            Ok(false) | Err(GitError::NotFound(_)) => Ok(whole_base.to_string()),
            Err(e) => Err(git_err(e)),
        }
    }

    /// True when the effective agent files hold the security reviewer. A file tracked only on the
    /// base branch does not count, because it never reaches `agents.json`.
    fn has_security_agent(&self) -> Result<bool, EngineError> {
        let name = format!("{SECURITY_AGENT}.md");
        Ok(self.effective_agent_files()?.iter().any(|f| f.name == name))
    }

    /// True when `checks.md` exists and has no FAIL line.
    fn latest_checks_ok(&self) -> Result<bool, EngineError> {
        let text = std::fs::read_to_string(self.job_dir.join("checks.md")).map_err(io_err)?;
        Ok(text.lines().any(|l| l.starts_with("PASS "))
            && !text.lines().any(|l| l.starts_with("FAIL ")))
    }

    /// Re-runs the mapped checks over the whole job diff on the final head.
    pub fn final_checks(&self) -> Result<ChecksReport, EngineError> {
        self.run_checks_now()
    }

    /// Applies a decision to the board.
    pub fn apply_decision(&self, outcome: &ReviewOutcome) -> Result<StageOutcome, EngineError> {
        match &outcome.decision {
            Decision::NeedsHuman { kind, reason } => {
                // A risky approve still needs the final checks to pass on the exact head.
                if *kind == ParkKind::RiskyDiff {
                    if let Some(outcome) = self.final_gate()? {
                        return Ok(outcome);
                    }
                }
                let parts = self.decision_parts(*kind, reason);
                self.park_with_resume(*kind, reason.clone(), parts, outcome.resume)
            }
            Decision::FixRound => {
                let text = std::fs::read_to_string(&outcome.review_path).map_err(io_err)?;
                let findings =
                    format!("The reviewer asked for changes. Fix these findings only.\n\n{text}");
                self.fix_or_park(
                    &findings,
                    "review asked for changes",
                    ParkKind::ChangesRemain,
                    "review reply",
                )
            }
            Decision::AutoMerge => {
                if let Some(outcome) = self.final_gate()? {
                    return Ok(outcome);
                }
                self.set_stage(Stage::Approve, None, false)?;
                self.ruling("auto-merge approved, checks green, reviewer approved")?;
                self.gate_approve(GateResult::Pass, "auto-merge", ApprovedBy::Auto);
                Ok(StageOutcome::Advanced(Stage::Approve))
            }
        }
    }

    /// Re-runs the checks on the final head and applies the gates.
    /// Returns `Some` when it started a fix round or parked, and `None` when everything passed.
    pub(crate) fn final_gate(&self) -> Result<Option<StageOutcome>, EngineError> {
        let reused = self.reusable_checks()?;
        let commands: Vec<String> = match &reused {
            Some(commands) => commands.clone(),
            None => {
                let report = self.final_checks()?;
                if !report.all_passed() {
                    let findings = format!(
                        "The final checks failed. Fix these failures only.\n\n{}",
                        report.failure_text()
                    );
                    return self
                        .fix_or_park(
                            &findings,
                            "final checks failed",
                            ParkKind::ChecksFailed,
                            "checks",
                        )
                        .map(Some);
                }
                report.results.iter().map(|r| r.command.clone()).collect()
            }
        };
        let paths = self.job_changed_paths()?;
        if let Some((kind, reason)) = self.gate_checks(&paths)? {
            return self.park_gate(kind, reason, &paths).map(Some);
        }
        let list = if commands.is_empty() {
            "none".to_string()
        } else {
            commands.join(", ")
        };
        let note = if reused.is_some() {
            " (reused from the checks stage)"
        } else {
            ""
        };
        self.ruling(&format!("checks ran: {list}{note}"))?;
        let detail = if reused.is_some() {
            let job = self.job()?;
            let head = job.head.as_deref().map_or("", short_sha);
            format!("reused the checks run on {head}")
        } else {
            format!("ran {} commands", commands.len())
        };
        self.gate(GateKey::FinalGate, GateResult::Pass, &detail);
        Ok(None)
    }
}

/// One role's reply with the verdict the driver took from it.
struct RolePart {
    role: &'static str,
    text: String,
    verdict: Verdict,
    /// True when the run failed or stalled without a verdict.
    failed: bool,
}

/// The number for the next sync review of a round: the highest saved one plus one.
pub(crate) fn next_sync_number(job_dir: &std::path::Path, round: u32) -> Result<u32, EngineError> {
    let prefix = format!("review-code-r{round}-sync");
    let mut highest = 0;
    for entry in std::fs::read_dir(job_dir)
        .map_err(io_err)?
        .filter_map(Result::ok)
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(digits) = name
            .strip_prefix(&prefix)
            .and_then(|rest| rest.strip_suffix(".md"))
        else {
            continue;
        };
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(k) = digits.parse::<u32>() {
            highest = highest.max(k);
        }
    }
    Ok(highest.saturating_add(1))
}

/// The outside-crates note of the Cargo lock check, cut into its fixed parts.
const OUTSIDE_PREFIX: &str = "cargo lock check: outside crates added: ";
const OUTSIDE_REMOVED: &str = "; removed: ";
const OUTSIDE_CHANGED: &str = "; source or checksum changed: ";
const OUTSIDE_SUFFIX: &str = ", diff stays risky";

/// How many crate names a one-line text shows per list.
const SHOWN_CRATES: usize = 5;

/// The first names of a `, `-separated crate list, with the count of the rest.
fn cap_list(list: &str) -> String {
    let names: Vec<&str> = list.split(", ").collect();
    if names.len() <= SHOWN_CRATES {
        return list.to_string();
    }
    format!(
        "{} (+{} more)",
        names[..SHOWN_CRATES].join(", "),
        names.len() - SHOWN_CRATES
    )
}

/// The outside-crates note with each crate list cut to a few names, or `None` for any other note.
fn cap_outside_note(note: &str) -> Option<String> {
    let (added, rest) = note
        .strip_prefix(OUTSIDE_PREFIX)?
        .split_once(OUTSIDE_REMOVED)?;
    let (removed, rest) = rest.split_once(OUTSIDE_CHANGED)?;
    let changed = rest.strip_suffix(OUTSIDE_SUFFIX)?;
    Some(format!(
        "{OUTSIDE_PREFIX}{}{OUTSIDE_REMOVED}{}{OUTSIDE_CHANGED}{}{OUTSIDE_SUFFIX}",
        cap_list(added),
        cap_list(removed),
        cap_list(changed)
    ))
}

/// The lock check's note for a one-line text. The ledger and the park card keep every crate name.
fn short_note(note: &str) -> String {
    cap_outside_note(note).unwrap_or_else(|| note.to_string())
}

/// The park reason of a risky diff: the risky paths, then the lock check's short note when there is one.
fn risk_reason(risky: &[String], note: Option<&str>, cfg: &Config) -> String {
    let summary = risk_summary(risky, cfg);
    match note {
        Some(note) => format!("{summary}; {}", short_note(note)),
        None => summary,
    }
}

/// The `risk` line: pass for a normal diff or one the Cargo lock check cleared, note for a risky one.
/// `note` is the lock check's note. A risky line carries its short form, a cleared line the whole note.
fn risk_line(risky: bool, paths: &[String], note: Option<&str>) -> (GateResult, String) {
    if risky {
        let mut text = format!("risky: {}", paths.join(", "));
        if let Some(note) = note {
            text.push_str("; ");
            text.push_str(&short_note(note));
        }
        return (GateResult::Note, text);
    }
    match note {
        Some(note) => (
            GateResult::Pass,
            format!("cleared by the Cargo lock check; {note}"),
        ),
        None => (GateResult::Pass, "normal".to_string()),
    }
}

/// The `review` line: pass when every role that ran approved, else fail. The detail names each
/// role's verdict, the open blockers, the skipped roles, the lines the review covered and the review file.
/// `covered` is the changed lines of the whole job, or `None` when a role gave no verdict.
fn review_line(
    parts: &[RolePart],
    skipped: &[&str],
    blockers: u32,
    covered: Option<usize>,
    file: &str,
) -> (GateResult, String) {
    let mut words: Vec<String> = parts
        .iter()
        .map(|p| {
            if p.failed {
                format!("{} did not finish", p.role)
            } else if p.verdict == Verdict::Missing {
                format!("{} gave no verdict", p.role)
            } else {
                format!("{} {}", p.role, p.verdict.as_word().to_uppercase())
            }
        })
        .collect();
    if blockers > 0 {
        words.push(format!("{blockers} blockers"));
    }
    words.extend(skipped.iter().map(|r| format!("{r} skipped (docs only)")));
    if let Some(lines) = covered {
        words.push(format!("all {lines} lines reviewed"));
    }
    words.push(file.to_string());
    let passed = !parts.is_empty() && parts.iter().all(|p| p.verdict == Verdict::Approve);
    let result = if passed {
        GateResult::Pass
    } else {
        GateResult::Fail
    };
    (result, words.join(", "))
}

/// The `budget` line, or `None` when the budget is stopped.
fn budget_line(
    state: factory_core::BudgetState,
    used: u64,
    budget: u64,
) -> Option<(GateResult, String)> {
    let result = match state {
        factory_core::BudgetState::Ok => GateResult::Pass,
        factory_core::BudgetState::Warn => GateResult::Note,
        factory_core::BudgetState::Stop => return None,
    };
    let percent = u128::from(used) * 100 / u128::from(budget.max(1));
    Some((result, format!("{percent}% used")))
}

/// True when security review may be skipped: the round changed something, the diff is not risky and
/// every changed path is under `docs/`. Markdown elsewhere can be an agent instruction, so it is never skippable.
fn security_skippable(paths: &[String], class: DiffClass) -> bool {
    class != DiffClass::Risky && !paths.is_empty() && paths.iter().all(|p| p.starts_with("docs/"))
}

/// The review file of several roles: a section per role without its own `VERDICT:` line, then the combined line.
/// The combined line is left out when the verdict is `Missing`.
fn merge_replies(parts: &[RolePart], combined: Verdict) -> String {
    let mut out = String::new();
    for part in parts {
        let mut lines: Vec<&str> = part.text.lines().collect();
        if parse_verdict(&part.text) != Verdict::Missing {
            if let Some(last) = lines.iter().rposition(|l| !l.trim().is_empty()) {
                lines.truncate(last);
            }
        }
        let word = match part.verdict {
            Verdict::Approve => "APPROVE",
            Verdict::Changes => "CHANGES",
            Verdict::Missing => "MISSING",
        };
        out.push_str(&format!("## {} review\n", part.role));
        for line in lines {
            out.push_str(line);
            out.push('\n');
        }
        out.push_str(&format!("Role verdict: {word}\n"));
    }
    match combined {
        Verdict::Approve => out.push_str("\nVERDICT: APPROVE\n"),
        Verdict::Changes => out.push_str("\nVERDICT: CHANGES\n"),
        Verdict::Missing => {}
    }
    out
}

pub fn review_stage(e: &Engine) -> Result<ReviewOutcome, EngineError> {
    e.review_stage()
}

pub fn apply_decision(e: &Engine, outcome: &ReviewOutcome) -> Result<StageOutcome, EngineError> {
    e.apply_decision(outcome)
}

pub fn final_checks(e: &Engine) -> Result<ChecksReport, EngineError> {
    e.final_checks()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risk_line_cleared_by_lock_says_so() {
        let (result, text) = risk_line(false, &[], Some("only lock bumps"));
        assert_eq!(result, GateResult::Pass);
        assert_eq!(text, "cleared by the Cargo lock check; only lock bumps");
        let (result, text) = risk_line(true, &["a.rs".to_string()], Some("x"));
        assert_eq!(result, GateResult::Note);
        assert_eq!(text, "risky: a.rs; x");
    }

    #[test]
    fn a_risky_line_carries_the_note() {
        let (result, text) = risk_line(true, &["a.rs".to_string()], Some("n"));
        assert_eq!(result, GateResult::Note);
        assert_eq!(text, "risky: a.rs; n");
        let (_, text) = risk_line(true, &["a.rs".to_string()], None);
        assert_eq!(text, "risky: a.rs");
    }

    #[test]
    fn the_reason_carries_the_note() {
        let cfg = Config {
            risk_paths: vec!["a.rs".into()],
            ..Config::default()
        };
        let paths = ["a.rs".to_string()];
        assert_eq!(
            risk_reason(&paths, Some("n"), &cfg),
            "risky paths (1): a.rs; n"
        );
        assert_eq!(risk_reason(&paths, None, &cfg), "risky paths (1): a.rs");
    }

    #[test]
    fn the_short_note_caps_long_lists() {
        let head = "cargo lock check: outside crates added: ";
        let tail = "; removed: none; source or checksum changed: none, diff stays risky";
        let seven = format!("{head}c1 1, c2 1, c3 1, c4 1, c5 1, c6 1, c7 1{tail}");
        assert_eq!(
            short_note(&seven),
            format!("{head}c1 1, c2 1, c3 1, c4 1, c5 1 (+2 more){tail}")
        );
        let five = format!("{head}c1 1, c2 1, c3 1, c4 1, c5 1{tail}");
        assert_eq!(short_note(&five), five);
        let other = "cargo lock check: a, b, c, d, e, f, g, diff stays risky";
        assert_eq!(short_note(other), other);
    }

    fn approving(role: &'static str) -> RolePart {
        RolePart {
            role,
            text: String::new(),
            verdict: Verdict::Approve,
            failed: false,
        }
    }

    #[test]
    fn review_line_names_the_coverage() {
        let parts = [approving("code"), approving("security")];
        let (result, text) = review_line(&parts, &[], 0, Some(1245), "review-code-r2.md");
        assert_eq!(result, GateResult::Pass);
        assert_eq!(
            text,
            "code APPROVE, security APPROVE, all 1245 lines reviewed, review-code-r2.md"
        );
        let (_, text) = review_line(&parts, &[], 0, None, "review-code-r2.md");
        assert_eq!(text, "code APPROVE, security APPROVE, review-code-r2.md");
    }

    fn touch(dir: &std::path::Path, name: &str) {
        std::fs::write(dir.join(name), "x").expect("write");
    }

    #[test]
    fn next_sync_number_takes_the_highest_plus_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        touch(dir.path(), "review-code-r1-sync1.md");
        touch(dir.path(), "review-code-r1-sync3.md");
        assert_eq!(next_sync_number(dir.path(), 1).expect("number"), 4);
    }

    #[test]
    fn next_sync_number_is_one_in_an_empty_folder() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(next_sync_number(dir.path(), 2).expect("number"), 1);
    }

    #[test]
    fn next_sync_number_ignores_other_rounds_and_bad_names() {
        let dir = tempfile::tempdir().expect("tempdir");
        for name in [
            "review-code-r10-sync5.md",
            "review-code-r1-syncx.md",
            "review-code-r1-sync.md",
            "review-code-r1-sync2.md.tmp",
            "review-code-r1-sync99999999999.md",
            "review-code-r1.md",
        ] {
            touch(dir.path(), name);
        }
        touch(dir.path(), "review-code-r1-sync2.md");
        assert_eq!(next_sync_number(dir.path(), 1).expect("number"), 3);
    }

    fn skippable(paths: &[&str]) -> bool {
        let paths: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
        security_skippable(&paths, DiffClass::Normal)
    }

    #[test]
    fn security_skippable_is_default_deny() {
        for paths in [
            &["docs/a.md"][..],
            &["docs/x/y.txt"],
            &["docs/a.md", "docs/b/c.md"],
        ] {
            assert!(skippable(paths), "{paths:?}");
        }
        for paths in [
            &["a.md"][..],
            &["README.md", "docs/a.md"],
            &["crates/factory-core/assets/global-command.md"],
            &["crates/factory-core/presets/legacy/rust-factory-builder.md"],
            &["crates/factory-core/presets/rust/commit-context.md"],
            &["Dockerfile"],
            &["docs/a.md", "Cargo.toml"],
            &[".claude/agents/x.md"],
            &["presets/rust/agents/x.md"],
            &["CLAUDE.md"],
            &["sub/AGENTS.md"],
            &[],
        ] {
            assert!(!skippable(paths), "{paths:?}");
        }
    }

    #[test]
    fn a_risky_diff_is_never_skippable() {
        assert!(!security_skippable(
            &["docs/a.md".to_string()],
            DiffClass::Risky
        ));
    }

    #[test]
    fn merge_replies_drops_the_role_verdict_lines_and_leaves_out_a_missing_verdict() {
        let parts = [
            RolePart {
                role: "code",
                text: "a\nVERDICT: APPROVE\n".to_string(),
                verdict: Verdict::Approve,
                failed: false,
            },
            RolePart {
                role: "security",
                text: "no verdict here".to_string(),
                verdict: Verdict::Missing,
                failed: false,
            },
        ];
        let text = merge_replies(&parts, Verdict::Missing);
        assert_eq!(
            text,
            "## code review\na\nRole verdict: APPROVE\n## security review\nno verdict here\nRole verdict: MISSING\n"
        );
        assert_eq!(parse_verdict(&text), Verdict::Missing);
    }
}
