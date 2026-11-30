//! The worktree rules around the `setup` commands.

use std::path::Path;

use factory_checks::{CheckResult, ChecksReport, DEFAULT_TIMEOUT};
use factory_core::gate_record::{GateKey, GateResult};
use factory_core::{write_atomic, ParkKind, ParkPart};
use factory_git::Worktree;

use crate::checks_stage::capped_list;
use crate::ports::git_err;
use crate::{Engine, EngineError, StageOutcome};

/// The file in the job folder that holds the output of a failed setup before the first build.
pub(crate) const SETUP_FAILURE_FILE: &str = "setup-failure.md";

/// The gate lines for the check commands that a failed setup kept from running.
pub(crate) fn setup_skipped_gates() -> [(GateKey, GateResult, &'static str); 2] {
    [
        (GateKey::Format, GateResult::Skipped, "setup failed"),
        (GateKey::Lint, GateResult::Skipped, "setup failed"),
    ]
}

/// A short list of paths on one line. Control characters become `?`, because setup chose the names.
fn printable_list(paths: &[String]) -> String {
    let names: Vec<String> = paths
        .iter()
        .map(|p| p.replace(char::is_control, "?"))
        .collect();
    capped_list(&names)
}

impl Engine<'_> {
    /// Runs setup before the first build of a job and parks the job when it fails. A rework, and a
    /// branch that already holds commits, run none, so the builder can fix a broken setup.
    pub(crate) fn pre_build_setup(
        &self,
        cwd: &Path,
        base: &str,
        branch: &str,
    ) -> Result<Option<StageOutcome>, EngineError> {
        if self.config.setup.is_empty() {
            return Ok(None);
        }
        let job = self.job()?;
        if job.round > 1 || self.job_dir.join("rework-note.md").exists() {
            return Ok(None);
        }
        let tip = self.repo.tip(branch).map_err(git_err)?;
        let commits = self.repo.commits_above(base, &tip).map_err(git_err)?;
        if !commits.is_empty() {
            return Ok(None);
        }
        let wt = self.job_worktree(&job, cwd, base, branch);
        let Some(failed) = self.run_setup(&wt, &self.repo.workdir_in(cwd))? else {
            return Ok(None);
        };
        let reason = format!("setup failed: {}: {}", failed.command, failed.summary);
        let report = ChecksReport {
            results: vec![failed],
        };
        let text = format!(
            "The setup command failed. Fix it.\n\n{}",
            report.failure_text()
        );
        write_atomic(&self.job_dir.join(SETUP_FAILURE_FILE), text.as_bytes())?;
        let part = ParkPart::new("Setup output", SETUP_FAILURE_FILE, &text);
        // The park writes the `checks` fail line.
        self.gate_lines(&setup_skipped_gates());
        self.park_with(ParkKind::SetupFailed, reason, vec![part])
            .map(Some)
    }

    /// Runs the `setup` commands in `workdir` and returns the failure, or `None` on success and for an
    /// empty `setup`. Setup that dirties a clean worktree fails and the worktree is restored. A worktree
    /// that was dirty before is never restored, so its uncommitted work survives. The returned command
    /// is redacted, because it reaches the board, the ledger and the job files.
    pub(crate) fn run_setup(
        &self,
        wt: &Worktree,
        workdir: &Path,
    ) -> Result<Option<CheckResult>, EngineError> {
        let commands = &self.config.setup;
        let Some(last) = commands.last() else {
            return Ok(None);
        };
        let was_clean = self.repo.worktree_is_clean(wt).map_err(git_err)?;
        let mut failed = factory_checks::run_setup(workdir, commands, DEFAULT_TIMEOUT);
        if was_clean {
            let dirty = self.repo.dirty_paths(wt).map_err(git_err)?;
            if !dirty.is_empty() {
                self.repo.restore_to_head(wt).map_err(git_err)?;
                let (command, tail) = match failed {
                    Some(f) => (f.command, f.tail),
                    None => (last.clone(), String::new()),
                };
                failed = Some(CheckResult {
                    command,
                    passed: false,
                    summary: format!("setup changed the worktree: {}", printable_list(&dirty)),
                    tail,
                });
            }
        }
        if let Some(f) = &mut failed {
            f.command = factory_telemetry::redact_command(&f.command);
        }
        match &failed {
            Some(f) => tracing::info!(
                event = "setup.run",
                command = %f.command,
                passed = false,
                summary = f.summary.as_str()
            ),
            None => {
                for command in commands {
                    tracing::info!(
                        event = "setup.run",
                        command = %factory_telemetry::redact_command(command),
                        passed = true
                    );
                }
            }
        }
        Ok(failed)
    }
}
