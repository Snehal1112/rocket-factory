use std::path::{Path, PathBuf};

use factory_checks::{
    append_notes, plan_checks_in, run_checks, write_checks_md, CheckPlan, ChecksReport, Workspace,
};
use factory_core::{
    added_test_files, code_paths_of,
    gate_record::{GateKey, GateResult},
    gate_uncovered, uncovered_paths, write_atomic, ChecksPass, Config, ParkKind, ParkPart,
    ReviewState, Stage,
};

use crate::decide::fix_rounds_used;
use crate::gate_record::GateTarget;
use crate::park::part_from_file;

/// The named check results kept on the board next to the review roles.
const GATES: [&str; 2] = ["format", "lint"];

const NO_TESTS_NOTE: &str = "no test file or test marker in a code diff";

/// None unless a changed code path has no planned check command and is not exempt. A risky diff is gated too.
/// A path that a rule matches but planned no command for carries a mark.
pub(crate) fn no_checks_reason(
    paths: &[String],
    unplanned: &[String],
    config: &Config,
) -> Option<String> {
    let uncovered = uncovered_paths(paths, config, unplanned);
    if uncovered.is_empty() {
        return None;
    }
    let names: Vec<String> = uncovered
        .into_iter()
        .map(|u| {
            if u.unplanned {
                format!("{} (a rule matches but planned no command)", u.path)
            } else {
                u.path
            }
        })
        .collect();
    Some(format!("no check covers {}", code_path_list(&names)))
}

/// `N changed code path(s): a, b, ...` with at most five names and a count of the rest.
fn code_path_list(code: &[String]) -> String {
    let n = code.len();
    let noun = if n == 1 { "path" } else { "paths" };
    format!("{n} changed code {noun}: {}", capped_list(code))
}

/// At most five names, comma separated, then `(+K more)` for the rest.
pub(crate) fn capped_list(names: &[String]) -> String {
    let mut text = names[..names.len().min(5)].join(", ");
    if names.len() > 5 {
        text.push_str(&format!(" (+{} more)", names.len() - 5));
    }
    text
}

/// The files with an added test. `diff_text` is None when the diff file could not be read, which finds none.
fn test_files_of(diff_text: Option<&str>, config: &Config) -> Vec<String> {
    diff_text.map_or_else(Vec::new, |t| added_test_files(t, config))
}

/// True when the diff has a code path and no added test.
pub(crate) fn no_tests_added(paths: &[String], diff_text: Option<&str>, config: &Config) -> bool {
    !code_paths_of(paths, config).is_empty() && test_files_of(diff_text, config).is_empty()
}

/// The pass detail of the no-tests gate: the first test file and a count of the rest, else no code changed.
fn test_added_detail(tests: &[String]) -> String {
    match tests {
        [] => "no code changed".to_string(),
        [one] => format!("test added in {one}"),
        [first, rest @ ..] => format!("test added in {first}, +{} more", rest.len()),
    }
}
use crate::ports::{git_err, io_err, now};
use crate::setup::setup_skipped_gates;
use crate::{Engine, EngineError, StageOutcome};

/// Logs one `check.run` event per command. The command goes through `redact_command`, the output tail is never logged.
fn log_check_results(report: &ChecksReport) {
    for r in &report.results {
        // A passing summary is taken from the command output, so only a failure's exit or timeout note is logged.
        let summary = if r.passed { "" } else { r.summary.as_str() };
        tracing::info!(
            event = "check.run",
            command = %factory_telemetry::redact_command(&r.command),
            passed = r.passed,
            summary = summary
        );
    }
}

/// The job file with the failing output of the last checks run, for a rework. Only the driver writes it.
pub const CHECKS_FAILURES_FILE: &str = "checks-failures.md";

/// Removes one old check file. A missing file is fine; any other error is pushed as `name: err`.
fn remove_old(dir: &Path, name: &str, errors: &mut Vec<String>) {
    if let Err(e) = std::fs::remove_file(dir.join(name)) {
        if e.kind() != std::io::ErrorKind::NotFound {
            errors.push(format!("{name}: {e}"));
        }
    }
}

/// Replaces `checks.md` and `checks-failures.md` with the files of this run. The old files go first,
/// so a failed write leaves no evidence from an earlier run. Each error comes back as a line that
/// names the file, nothing is raised.
pub(crate) fn save_check_files(
    job_dir: &Path,
    report: &ChecksReport,
    notes: &[String],
) -> Vec<String> {
    let mut errors = Vec::new();
    remove_old(job_dir, "checks.md", &mut errors);
    remove_old(job_dir, CHECKS_FAILURES_FILE, &mut errors);
    let md = job_dir.join("checks.md");
    match write_checks_md(&md, report) {
        Ok(()) => {
            if let Err(e) = append_notes(&md, notes) {
                errors.push(format!("checks.md: {e}"));
            }
        }
        Err(e) => errors.push(format!("checks.md: {e}")),
    }
    if !report.all_passed() {
        let text = report.failure_text();
        if let Err(e) = write_atomic(&job_dir.join(CHECKS_FAILURES_FILE), text.as_bytes()) {
            errors.push(format!("{CHECKS_FAILURES_FILE}: {e}"));
        }
    }
    errors
}

impl Engine<'_> {
    /// Runs the mapped checks over the whole job diff and writes `checks.md`. A write error is logged
    /// and the report is still returned, so the decision does not depend on the file. `setup` runs
    /// first when a check command is planned, and its failure takes the place of the checks.
    pub(crate) fn run_checks_now(&self) -> Result<ChecksReport, EngineError> {
        let (head, workdir, mut plan) = self.planned_checks()?;
        let runs_setup = !plan.commands.is_empty() && !self.config.setup.is_empty();
        let setup_failure = if runs_setup {
            let job = self.job()?;
            let base = job.base.as_deref().unwrap_or_default();
            let wt = self.job_worktree(&job, &self.worktree()?, base, &job.branch);
            self.run_setup(&wt, &workdir)?
        } else {
            None
        };
        let setup_failed = setup_failure.is_some();
        let report = match setup_failure {
            Some(failed) => ChecksReport {
                results: vec![failed],
            },
            None => {
                if runs_setup {
                    plan.notes
                        .push(format!("setup passed: {}", self.config.setup.join("; ")));
                }
                let report = run_checks(&workdir, &plan);
                log_check_results(&report);
                report
            }
        };
        for e in save_check_files(&self.job_dir, &report, &plan.notes) {
            let msg = format!("checks.md could not be written: {e}");
            tracing::error!(event = "step.error", step = "checks_md", msg = %msg);
            if let Err(re) = self.ruling(&msg) {
                tracing::error!(event = "step.error", step = "checks_md", msg = %format!("ledger ruling failed: {re}"));
            }
        }
        self.record_gates(&plan, &report)?;
        let pass = report.all_passed().then(|| ChecksPass {
            head,
            commands: report.results.iter().map(|r| r.command.clone()).collect(),
        });
        self.update(|j| {
            j.checks_pass = pass;
            Ok(())
        })?;
        self.gate_checks_run(&plan, &report, setup_failed);
        Ok(report)
    }

    /// Records `format`, `lint` and `checks` for one checks run. It runs outside every board closure.
    /// With `setup_failed` the report holds only the failed setup command, so no check command ran.
    fn gate_checks_run(&self, plan: &CheckPlan, report: &ChecksReport, setup_failed: bool) {
        if setup_failed {
            // `run_setup` returns redacted commands.
            let commands: Vec<&str> = report.results.iter().map(|r| r.command.as_str()).collect();
            let detail = format!("setup failed: {}", commands.join(", "));
            let [format, lint] = setup_skipped_gates();
            self.gate_lines(&[format, lint, (GateKey::Checks, GateResult::Fail, &detail)]);
            return;
        }
        // `format` and `lint` come first, so a checks park stops at `checks`, the last fail line.
        let mut lines = Vec::new();
        for (name, key) in [("format", GateKey::Format), ("lint", GateKey::Lint)] {
            let results: Vec<_> = report
                .results
                .iter()
                .filter(|r| plan.gate_of(&r.command) == Some(name))
                .collect();
            if results.is_empty() {
                lines.push((key, GateResult::Skipped, format!("no {name} command")));
                continue;
            }
            // Commands go through `redact_command`, as in the log.
            let commands: Vec<String> = results
                .iter()
                .map(|r| factory_telemetry::redact_command(&r.command))
                .collect();
            let mut detail = commands.join(", ");
            let result = if !results.iter().all(|r| r.passed) {
                GateResult::Fail
            } else {
                let uncovered =
                    gate_uncovered(&plan.changed, plan.gate_paths.get(name), &self.config);
                if uncovered.is_empty() {
                    GateResult::Pass
                } else {
                    detail.push_str(&format!("; not covered: {}", capped_list(&uncovered)));
                    GateResult::Note
                }
            };
            lines.push((key, result, detail));
        }
        let total = report.results.len();
        let passed = report.results.iter().filter(|r| r.passed).count();
        let result = if report.all_passed() {
            GateResult::Pass
        } else {
            GateResult::Fail
        };
        lines.push((
            GateKey::Checks,
            result,
            format!("{passed} of {total} commands passed"),
        ));
        let lines: Vec<_> = lines
            .iter()
            .map(|(key, result, detail)| (*key, *result, detail.as_str()))
            .collect();
        self.gate_lines(&lines);
    }

    /// The head of the whole job diff, the workdir and the check plan for the scoped changed paths.
    fn planned_checks(&self) -> Result<(String, PathBuf, CheckPlan), EngineError> {
        let (base, head) = self.job_range()?;
        let raw = self.repo.changed_paths(&base, &head).map_err(git_err)?;
        let workdir = self.repo.workdir_in(&self.worktree()?);
        let plan = self.plan_for(&self.repo.scoped_paths(&raw), &workdir);
        Ok((head, workdir, plan))
    }

    /// The commands of the passing checks run when the final gate may reuse it, else `None`. It holds
    /// only when the head is the one that passed, the worktree is clean and the planned commands are
    /// the same. Any doubt or error gives `None`, so the checks run again.
    pub(crate) fn reusable_checks(&self) -> Result<Option<Vec<String>>, EngineError> {
        let job = self.job()?;
        let Some(pass) = job.checks_pass.clone() else {
            return Ok(None);
        };
        if job.head.as_deref() != Some(pass.head.as_str()) {
            return Ok(None);
        }
        let (Some(cwd), Some(base)) = (job.worktree.as_deref(), job.base.as_deref()) else {
            return Ok(None);
        };
        let wt = self.job_worktree(&job, cwd, base, &job.branch);
        if !self.repo.worktree_is_clean(&wt).unwrap_or(false) {
            return Ok(None);
        }
        let Ok((_, _, plan)) = self.planned_checks() else {
            return Ok(None);
        };
        Ok((plan.commands == pass.commands).then_some(pass.commands))
    }

    /// Puts the `format` and `lint` results on the board. A gate with no result has no entry.
    fn record_gates(&self, plan: &CheckPlan, report: &ChecksReport) -> Result<(), EngineError> {
        self.update(|j| {
            for gate in GATES {
                let mut results = report
                    .results
                    .iter()
                    .filter(|r| plan.gate_of(&r.command) == Some(gate))
                    .peekable();
                if results.peek().is_none() {
                    j.reviews.remove(gate);
                } else if results.all(|r| r.passed) {
                    j.set_review(gate, ReviewState::Pass);
                } else {
                    j.set_review(gate, ReviewState::Changes);
                }
            }
            Ok(())
        })
    }

    /// The paths changed by the whole job diff, relative to the project folder.
    pub(crate) fn job_changed_paths(&self) -> Result<Vec<String>, EngineError> {
        Ok(self.repo.scoped_paths(&self.job_changed_paths_raw()?))
    }

    /// The paths changed by the whole job diff, relative to the repo root.
    pub(crate) fn job_changed_paths_raw(&self) -> Result<Vec<String>, EngineError> {
        let (base, head) = self.job_range()?;
        self.repo.changed_paths(&base, &head).map_err(git_err)
    }

    /// The commits that hold the whole job diff. It starts at the merge base with the base branch,
    /// because a sync moves the head onto main and leaves the recorded base behind. This holds for
    /// root and subfolder projects alike.
    pub(crate) fn job_range(&self) -> Result<(String, String), EngineError> {
        let job = self.job()?;
        let base = job
            .base
            .clone()
            .ok_or_else(|| EngineError::Msg("job has no base".into()))?;
        let head = job
            .head
            .clone()
            .ok_or_else(|| EngineError::Msg("job has no head".into()))?;
        let from = self.range_start(&base, &head)?;
        Ok((from, head))
    }

    /// The start of the whole job diff for the given head, see `job_range`. The recorded base is
    /// not used, because after a sync it would pull in every path main changed since the fork.
    pub(crate) fn range_start(&self, _base: &str, head: &str) -> Result<String, EngineError> {
        self.repo
            .merge_base(self.repo.base_branch(), head)
            .map_err(git_err)
    }

    /// The no-checks gate: a park kind and reason when a changed code path has no planned check command.
    pub(crate) fn gate_checks(
        &self,
        paths: &[String],
    ) -> Result<Option<(ParkKind, String)>, EngineError> {
        let workdir = self.repo.workdir_in(&self.worktree()?);
        let plan = self.plan_for(paths, &workdir);
        let reason = no_checks_reason(paths, &plan.unplanned, &self.config);
        if reason.is_none() {
            let n = code_paths_of(paths, &self.config).len();
            let detail = if n == 0 {
                "no code paths".to_string()
            } else {
                format!("all {n} code paths covered")
            };
            self.gate(GateKey::NoChecks, GateResult::Pass, &detail);
        }
        Ok(reason.map(|r| (ParkKind::NoChecks, r)))
    }

    /// Parks a job that a gate stopped, with the checks and the reason as evidence.
    pub(crate) fn park_gate(
        &self,
        kind: ParkKind,
        reason: String,
        paths: &[String],
    ) -> Result<StageOutcome, EngineError> {
        self.ruling(&format!("parked, {reason}"))?;
        // A scope violation parks before any review, so only the other gates lead with the review.
        let mut parts = if kind == ParkKind::Other {
            Vec::new()
        } else {
            self.lead_parts(paths)
        };
        parts.extend(part_from_file(&self.job_dir, "checks.md", "Checks"));
        parts.push(ParkPart::new("Why it stopped", "driver", &reason));
        // A scope violation is a checks failure, but the job is at the review stage when it parks.
        let target = if kind == ParkKind::Other {
            GateTarget::Key(GateKey::Checks)
        } else {
            GateTarget::FromKind
        };
        self.park_with_target(kind, reason, parts, kind.resume(), target)
    }

    /// Plans the checks. The cargo workspace map is loaded only when a command needs it, and a
    /// failed load falls back to the folder rule with a note in `checks.md`.
    fn plan_for(&self, scoped: &[String], workdir: &Path) -> CheckPlan {
        let needs_map = self.config.checks.iter().any(|r| {
            r.all_commands()
                .any(|c| c.contains("{crate}") || c.contains("{dependents}"))
        });
        if !needs_map || !workdir.join("Cargo.toml").is_file() {
            return plan_checks_in(scoped, &self.config, None);
        }
        match Workspace::load(workdir) {
            Ok(ws) => plan_checks_in(scoped, &self.config, Some(&ws)),
            Err(e) => {
                let mut plan = plan_checks_in(scoped, &self.config, None);
                plan.notes
                    .push(format!("NOTE workspace map unavailable: {e}"));
                plan
            }
        }
    }

    /// Starts a fix round with `findings`, or parks the job when the rounds are used up.
    pub(crate) fn fix_or_park(
        &self,
        findings: &str,
        reason: &str,
        kind: ParkKind,
        source: &str,
    ) -> Result<StageOutcome, EngineError> {
        let job = self.job()?;
        let used = fix_rounds_used(job.round, job.rework_base);
        let paths = self.job_changed_paths()?;
        let risky = self.risk(&paths).is_risky();
        if used >= self.config.fix_rounds_for(risky) {
            let title = if kind == ParkKind::ChecksFailed {
                "Failing checks"
            } else {
                "Reviewer findings"
            };
            // A risky diff leads with the review and the risk, like every other risky park.
            let mut parts = if risky {
                self.lead_parts(&paths)
            } else {
                Vec::new()
            };
            parts.push(ParkPart::new(title, source, findings));
            // The checks run already wrote the `checks: fail` line, so a checks park adds none.
            let target = if kind == ParkKind::ChecksFailed {
                GateTarget::NoFailLine
            } else {
                GateTarget::FromKind
            };
            return self.park_with_target(
                kind,
                format!("{reason} after {used} fix rounds"),
                parts,
                kind.resume(),
                target,
            );
        }
        let next = job.round + 1;
        std::fs::write(self.job_dir.join(format!("changes-r{next}.md")), findings)
            .map_err(io_err)?;
        // A fix round moves review back to build. That is a backward move, so it is forced and logged as a ruling.
        // The source tells the builder step what to do when the fix round changes nothing.
        let fix_source = if kind == ParkKind::ChecksFailed {
            "checks"
        } else {
            "review"
        };
        let escalate = crate::escalation::escalation_for(
            used,
            self.config.escalate_after_fix_rounds,
            self.config.escalation_model.as_deref(),
            self.job_model().as_deref(),
            job.escalated_model.as_deref(),
        );
        let newly = escalate
            .clone()
            .filter(|m| Some(m) != job.escalated_model.as_ref());
        self.update(|j| {
            j.round = next;
            j.fix_source = Some(fix_source.to_string());
            if escalate.is_some() {
                j.escalated_model = escalate;
            }
            j.reset_reviews();
            crate::ports::set_stage_logged(j, Stage::Build, None, true, now())
        })?;
        self.ruling(&format!("fix round {next}, {reason}"))?;
        if let Some(model) = newly {
            self.ruling(&format!(
                "escalated the builder to {model} (fix round {next}, {reason})"
            ))?;
        }
        Ok(StageOutcome::Advanced(Stage::Build))
    }

    /// Runs the checks. On a failure the job goes back to `build` with the trimmed output.
    pub fn checks_stage(&self) -> Result<StageOutcome, EngineError> {
        // Files outside the project folder park the job before any check runs.
        let job = self.job()?;
        if let Some(head) = job.head.as_deref() {
            if let Some(reason) = crate::scope::scope_violation(self.repo, head)? {
                return self.park_gate(ParkKind::Other, reason, &[]);
            }
        }
        let report = self.run_checks_now()?;
        let round = self.job()?.round;
        if report.all_passed() {
            self.ruling(&format!("checks round {round} pass"))?;
            let paths = self.job_changed_paths()?;
            if let Some((kind, reason)) = self.gate_checks(&paths)? {
                return self.park_gate(kind, reason, &paths);
            }
            {
                let (base, head) = self.job_range()?;
                let whole = self
                    .repo
                    .diff_to_files(&base, &head, &self.job_dir)
                    .map_err(git_err)?;
                let text = std::fs::read_to_string(&whole.diff).ok();
                let tests = test_files_of(text.as_deref(), &self.config);
                let code = code_paths_of(&paths, &self.config);
                if tests.is_empty() && !code.is_empty() {
                    if self.config.require_tests {
                        let reason = format!("no test was added in {}", code_path_list(&code));
                        return self.park_gate(ParkKind::NoTests, reason, &paths);
                    }
                    self.ruling(NO_TESTS_NOTE)?;
                    self.gate(GateKey::NoTests, GateResult::Note, &code_path_list(&code));
                } else {
                    self.gate(
                        GateKey::NoTests,
                        GateResult::Pass,
                        &test_added_detail(&tests),
                    );
                }
            }
            return Ok(StageOutcome::Advanced(Stage::Review));
        }
        self.ruling(&format!("checks round {round} fail"))?;
        let findings = format!(
            "The checks failed. Fix these failures only.\n\n{}",
            report.failure_text()
        );
        self.fix_or_park(&findings, "checks failed", ParkKind::ChecksFailed, "checks")
    }
}

pub fn checks_stage(e: &Engine) -> Result<StageOutcome, EngineError> {
    e.checks_stage()
}

#[cfg(test)]
mod gate_tests {
    use super::*;

    fn paths(p: &[&str]) -> Vec<String> {
        p.iter().map(|s| s.to_string()).collect()
    }

    fn rule(glob: &str) -> factory_core::CheckRule {
        factory_core::CheckRule {
            paths: vec![glob.into()],
            commands: vec!["true".into()],
            ..factory_core::CheckRule::default()
        }
    }

    #[test]
    fn no_checks_reason_names_five_paths_and_a_count() {
        let all = paths(&["a.rs", "b.rs", "c.rs", "d.rs", "e.rs", "f.rs", "g.rs"]);
        let reason = no_checks_reason(&all, &[], &Config::default()).expect("a reason");
        assert_eq!(
            reason,
            "no check covers 7 changed code paths: a.rs, b.rs, c.rs, d.rs, e.rs (+2 more)"
        );
    }

    #[test]
    fn no_checks_reason_marks_unplanned_paths() {
        let reason = no_checks_reason(
            &paths(&["a.rs", "Cargo.toml"]),
            &paths(&["Cargo.toml"]),
            &Config::default(),
        )
        .expect("a reason");
        assert_eq!(
            reason,
            "no check covers 2 changed code paths: a.rs, Cargo.toml (a rule matches but planned no command)"
        );
    }

    #[test]
    fn no_checks_reason_keeps_the_five_name_cap_with_marks() {
        let all = paths(&["a.rs", "b.rs", "c.rs", "d.rs", "e.rs", "f.rs", "g.rs"]);
        let reason =
            no_checks_reason(&all, &paths(&["b.rs"]), &Config::default()).expect("a reason");
        assert!(
            reason.starts_with("no check covers 7 changed code paths: "),
            "{reason}"
        );
        assert!(
            reason.contains("b.rs (a rule matches but planned no command)"),
            "{reason}"
        );
        assert!(reason.ends_with("(+2 more)"), "{reason}");
    }

    #[test]
    fn one_path_reads_singular() {
        let reason =
            no_checks_reason(&paths(&["a.rs"]), &[], &Config::default()).expect("a reason");
        assert_eq!(reason, "no check covers 1 changed code path: a.rs");
    }

    #[test]
    fn partial_coverage_names_the_gap() {
        let c = Config {
            checks: vec![rule("src/**")],
            ..Config::default()
        };
        let reason =
            no_checks_reason(&paths(&["src/a.rs", "Cargo.lock"]), &[], &c).expect("a reason");
        assert_eq!(reason, "no check covers 1 changed code path: Cargo.lock");
    }

    #[test]
    fn a_fully_covered_diff_is_not_gated() {
        let c = Config {
            checks: vec![rule("**")],
            ..Config::default()
        };
        assert!(no_checks_reason(&paths(&["a.rs"]), &[], &c).is_none());
    }

    #[test]
    fn unchecked_paths_are_exempt() {
        let c = Config {
            unchecked_paths: vec!["LICENSE".into()],
            ..Config::default()
        };
        assert!(no_checks_reason(&paths(&["LICENSE"]), &[], &c).is_none());
    }

    #[test]
    fn doc_paths_are_never_uncovered() {
        assert!(
            no_checks_reason(&paths(&["README.md", "docs/a.md"]), &[], &Config::default())
                .is_none()
        );
        assert!(no_checks_reason(&[], &[], &Config::default()).is_none());
    }

    /// A diff with one added line per file, in the order given.
    fn diff_of(files: &[(&str, &str)]) -> String {
        files
            .iter()
            .map(|(path, line)| {
                format!(
                    "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1,1 +1,2 @@\n+{line}\n"
                )
            })
            .collect()
    }

    #[test]
    fn no_tests_added_is_true_for_a_code_diff_with_neither_path_nor_marker() {
        let diff = diff_of(&[("src/a.rs", "fn a() {}")]);
        assert!(no_tests_added(
            &paths(&["src/a.rs"]),
            Some(&diff),
            &Config::default()
        ));
    }

    #[test]
    fn a_test_path_or_a_marker_or_docs_only_is_not_flagged() {
        let c = Config::default();
        let with_path = diff_of(&[("src/a.rs", "x"), ("tests/a.rs", "x")]);
        assert!(!no_tests_added(
            &paths(&["src/a.rs", "tests/a.rs"]),
            Some(&with_path),
            &c
        ));
        let with_marker = diff_of(&[("src/a.rs", "#[cfg(test)]")]);
        assert!(!no_tests_added(
            &paths(&["src/a.rs"]),
            Some(&with_marker),
            &c
        ));
        let docs = diff_of(&[("docs/a.md", "x")]);
        assert!(!no_tests_added(&paths(&["docs/a.md"]), Some(&docs), &c));
        assert!(!no_tests_added(&[], Some(&docs), &c));
    }

    #[test]
    fn a_test_path_without_an_added_line_is_not_a_test() {
        let diff = diff_of(&[("src/a.rs", "x")]);
        assert!(no_tests_added(
            &paths(&["src/a.rs", "tests/a.rs"]),
            Some(&diff),
            &Config::default()
        ));
    }

    #[test]
    fn an_unreadable_diff_counts_as_no_test() {
        let c = Config::default();
        assert!(no_tests_added(&paths(&["src/a.rs"]), None, &c));
        assert!(no_tests_added(
            &paths(&["tests/a.rs", "src/a.rs"]),
            None,
            &c
        ));
    }

    #[test]
    fn the_pass_detail_names_the_first_test_file() {
        assert_eq!(test_added_detail(&[]), "no code changed");
        assert_eq!(
            test_added_detail(&paths(&["tests/a.rs"])),
            "test added in tests/a.rs"
        );
        assert_eq!(
            test_added_detail(&paths(&["tests/a.rs", "tests/b.rs", "src/c.ts"])),
            "test added in tests/a.rs, +2 more"
        );
    }

    #[test]
    fn a_risky_diff_is_gated_too() {
        let all = paths(&["src-tauri/src/lib.rs"]);
        assert!(no_checks_reason(&all, &[], &Config::default()).is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(command: &str, passed: bool, tail: &str) -> factory_checks::CheckResult {
        factory_checks::CheckResult {
            command: command.to_string(),
            passed,
            summary: if passed { "ok".into() } else { "exit 1".into() },
            tail: tail.to_string(),
        }
    }

    /// Makes the next `write_atomic` of `name` in `dir` fail, by putting a folder at its temp path.
    fn block_write(dir: &Path, name: &str) {
        std::fs::create_dir(dir.join(format!(".{name}.{}.tmp", std::process::id())))
            .expect("block");
    }

    #[test]
    fn save_check_files_writes_failures_for_a_failing_report() {
        let dir = tempfile::tempdir().expect("tempdir");
        let report = ChecksReport {
            results: vec![result("cargo test", false, "error[E0425]: x")],
        };
        assert!(save_check_files(dir.path(), &report, &[]).is_empty());
        let text =
            std::fs::read_to_string(dir.path().join(CHECKS_FAILURES_FILE)).expect("failures");
        assert_eq!(text, report.failure_text());
        assert!(text.contains("error[E0425]: x"), "{text}");
    }

    #[test]
    fn save_check_files_removes_old_failures_on_a_pass() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join(CHECKS_FAILURES_FILE), "old").expect("old");
        let report = ChecksReport {
            results: vec![result("cargo test", true, "")],
        };
        assert!(save_check_files(dir.path(), &report, &[]).is_empty());
        assert!(!dir.path().join(CHECKS_FAILURES_FILE).exists());
        let md = std::fs::read_to_string(dir.path().join("checks.md")).expect("checks.md");
        assert!(md.starts_with("# Checks"), "{md}");
        assert!(md.contains("PASS cargo test"), "{md}");
    }

    #[test]
    fn save_check_files_writes_no_failures_for_an_empty_report() {
        let dir = tempfile::tempdir().expect("tempdir");
        let report = ChecksReport { results: vec![] };
        assert!(save_check_files(dir.path(), &report, &[]).is_empty());
        assert!(!dir.path().join(CHECKS_FAILURES_FILE).exists());
        let md = std::fs::read_to_string(dir.path().join("checks.md")).expect("checks.md");
        assert!(md.contains("PASS none"), "{md}");
    }

    #[test]
    fn save_check_files_leaves_no_stale_pass_when_the_write_fails() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("checks.md"), "# Checks\n\nPASS old (ok)\n").expect("old");
        block_write(dir.path(), "checks.md");
        let report = ChecksReport {
            results: vec![result("cargo test", false, "boom")],
        };
        let errors = save_check_files(dir.path(), &report, &[]);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with("checks.md:"), "{errors:?}");
        assert!(!dir.path().join("checks.md").exists());
        let text =
            std::fs::read_to_string(dir.path().join(CHECKS_FAILURES_FILE)).expect("failures");
        assert_eq!(text, report.failure_text());
    }
}
