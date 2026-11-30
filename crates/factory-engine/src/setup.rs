//! The worktree rules around the `setup` commands.

use std::path::Path;

use factory_checks::{CheckResult, DEFAULT_TIMEOUT};
use factory_git::Worktree;

use crate::ports::git_err;
use crate::{Engine, EngineError};

impl Engine<'_> {
    /// Runs the `setup` commands in `workdir` and returns the failure, or `None` on success and for an
    /// empty `setup`. Setup that dirties a clean worktree fails and the worktree is restored. A worktree
    /// that was dirty before is never restored, so its uncommitted work survives.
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
                    summary: format!("setup changed the worktree: {}", dirty.join(", ")),
                    tail,
                });
            }
        }
        match &failed {
            Some(f) => tracing::info!(
                event = "setup.run",
                command = %factory_telemetry::redact_command(&f.command),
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
