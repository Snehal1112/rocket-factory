use std::path::{Path, PathBuf};

use factory_agent::{AgentRun, SessionHook, StopReason};
use factory_core::gate_record::{GateKey, GateResult};
use factory_core::{
    builder_rulings, builder_status, is_agent_file_name, parse_builder_status, BuilderStatus,
    ParkKind, ParkPart, ResumeAt, Stage, TaskSession, TaskState,
};
use factory_git::Worktree;

use crate::carry::{carry_decision, carry_idle_limit, Carry, CarryInput};
use crate::park::{builder_blocked_parts, builder_stop_parts, part_from_file};
use crate::ports::{git_err, now, one_line, short_sha, JobView};
use crate::tasks::{parse_tasks, PlanTask};
use crate::{BoardStore, Engine, EngineError, StageOutcome};

/// The most characters of a builder reply kept in `builder-r{round}.md`.
const REPLY_CAP: usize = 6000;

/// The subject of a task snapshot commit. It stays on the job branch, and the squash
/// commit on the base branch carries the job message.
fn snapshot_subject(n: u32, title: &str) -> String {
    format!("wip: task {n} {title}")
}

/// What a snapshot of the builder's uncommitted work did.
enum Snapshot {
    /// A `wip:` commit was made; it holds the new branch tip.
    Made(String),
    /// Nothing was left to stage.
    Nothing,
    /// The builder moved HEAD off the job branch; it holds the park reason.
    OffBranch(String),
}

/// Which whole-plan builder a build pass runs.
enum BuildArm {
    /// A fix round in a fresh session, with its findings file.
    FreshFix(PathBuf),
    /// A fix round that resumes the stored session, with its findings file and the session id.
    Resume(PathBuf, String),
    /// The first build, with the findings of a rework when there are any.
    First(Option<PathBuf>),
}

/// True when the run failed because its session no longer exists.
fn session_gone(run: &AgentRun) -> bool {
    run.error
        .as_deref()
        .is_some_and(|e| e.contains("No conversation found"))
}

/// The saved session id when it belongs to task `n` and the branch is still at the recorded tip.
fn saved_session(job: &JobView, n: u32, tip: &str) -> Option<String> {
    job.task_session
        .as_ref()
        .filter(|s| s.task == n && s.tip == tip)
        .map(|s| s.id.clone())
}

/// True when the job escalated to a model the stored builder session did not run on.
fn needs_fresh_session(job: &JobView) -> bool {
    match &job.escalated_model {
        Some(model) => job.builder_session_model.as_ref() != Some(model),
        None => false,
    }
}

/// The ruling when the last builder's session is cold and large, so a fix round should not resume it.
fn cold_session(
    last: Option<&factory_core::BuilderLast>,
    idle_limit: u64,
    max_ctx: u64,
    now: u64,
) -> Option<String> {
    let last = last?;
    let idle = now.saturating_sub(last.ended_at);
    (idle > idle_limit && last.end_ctx > max_ctx).then(|| {
        format!(
            "fresh fix builder (idle {idle}s over {idle_limit}s, context {} over {max_ctx})",
            last.end_ctx
        )
    })
}

/// True when the next build call runs a task agent. A job with a builder session but no task count is a
/// legacy whole-plan job and never does.
pub(crate) fn is_mid_task(job: &JobView, tasks: &[PlanTask]) -> bool {
    let legacy = job.session_id.is_some() && job.task_index == 0;
    !legacy && (job.task_index as usize) < tasks.len()
}

impl Engine<'_> {
    /// Runs the builder, then records the new head. With a task list in `plan.md` it runs one task agent per
    /// call and stays in Build until the last task has a commit. Fix rounds resume the last session unless it is
    /// escalated, or cold and large.
    pub fn build_stage(&self) -> Result<StageOutcome, EngineError> {
        // Provider changes must clear old session ids before this stage copies them into specs.
        self.sync_provider()?;
        let job = self.job()?;
        let tasks = parse_tasks(&std::fs::read_to_string(&self.plan_file).unwrap_or_default());
        // A board an older driver left mid-batch is recovered before any builder runs.
        if job.batch_snapshot.is_some() {
            if let Some(out) = self.machine_gate(job.worktree.as_deref())? {
                return Ok(out);
            }
            return self.resume_old_batch(&job);
        }
        if let Some(out) = self.series_guard(&job)? {
            return Ok(out);
        }
        // The machine must be fine before any worktree, ledger line or board write of the pass.
        if let Some(out) = self.machine_gate(job.worktree.as_deref())? {
            return Ok(out);
        }
        let mut job = self.job()?;
        // A no-change mark of an older round ends when the next build round begins. A review retried in the
        // same round keeps it. The write is best effort, because the review compares the round anyway.
        if job.no_change_round.is_some_and(|r| r < job.round) {
            let _ = self.update(|j| {
                j.no_change_round = None;
                Ok(())
            });
            job = self.job()?;
        }
        if is_mid_task(&job, &tasks) {
            return self.build_task(&job, &tasks);
        }
        let fresh = job.worktree.is_none();
        // A rework of a job parked mid-task leaves a note and keeps the round, so a note marks a fix round too.
        let fixing = job.round > 1 || self.job_dir.join("rework-note.md").exists();
        // A fix round or rework on a model other than the stored session's starts a fresh session.
        let escalated = !fresh && fixing && needs_fresh_session(&job);
        // A fix round or rework that would resume a cold, large session starts a fresh session too. The idle
        // limit is the Anthropic cache TTL, so Codex sessions always resume.
        let codex = self.config.agent_cli() == "codex";
        let cold = if !fresh && !escalated && !codex && fixing && job.session_id.is_some() {
            cold_session(
                job.builder_last.as_ref(),
                carry_idle_limit(self.config.cache_ttl.as_deref()),
                self.config.fix_fresh_over_ctx,
                now().max(0.0) as u64,
            )
        } else {
            None
        };
        let fresh_fix = escalated || cold.is_some();
        // A fix round stays a fix round when its session was cleared, so only round 0 or 1 builds without a session are new work.
        let new_work = !fresh_fix && (fresh || (job.session_id.is_none() && job.round <= 1));
        let (cwd, base, previous_head, branch) = if fresh {
            let (cwd, base, branch) = self.start_worktree(&job)?;
            self.ledger_task(
                1,
                TaskState::Dispatched,
                &format!("BASE {base}, {}", self.builder_model()),
            )?;
            (cwd, base, None, branch)
        } else {
            let (cwd, base) = self.existing_worktree(&job)?;
            (cwd, base, job.head.clone(), job.branch.clone())
        };
        if let Some(out) = self.pre_build_setup(&cwd, &base, &branch)? {
            return Ok(out);
        }
        if let Some(text) = &cold {
            self.ruling(text)?;
        }
        let mut first_findings: Option<PathBuf> = None;
        let arm = match &job.session_id {
            _ if fresh_fix => BuildArm::FreshFix(self.fix_findings(&job)?),
            Some(session) if !fresh => BuildArm::Resume(self.fix_findings(&job)?, session.clone()),
            _ => {
                // A fresh build that fixes something, such as a rework after a re-cut, still gets the findings.
                let findings = if fixing {
                    self.fix_findings(&job).ok()
                } else {
                    None
                };
                first_findings = findings.clone();
                BuildArm::First(findings)
            }
        };
        let spec_for = |failed: Option<&AgentRun>| match &arm {
            BuildArm::FreshFix(findings) => self.builder_fix_fresh_spec(&job, &cwd, findings),
            // A resume whose session is gone reruns as a fresh fix round.
            BuildArm::Resume(findings, _) if failed.is_some_and(session_gone) => {
                self.builder_fix_fresh_spec(&job, &cwd, findings)
            }
            BuildArm::Resume(findings, session) => {
                self.builder_resume_spec(&job, &cwd, findings, session)
            }
            BuildArm::First(findings) => self.builder_first_spec(&job, &cwd, findings.as_deref()),
        };
        let tip_before = self.repo.tip(&branch).map_err(git_err)?;
        let rerun = |failed: &AgentRun| spec_for(Some(failed));
        let run = match self.run_builder_recovering(
            spec_for(None),
            &rerun,
            &mut || Ok(()),
            &cwd,
            None,
        )? {
            Ok(run) => run,
            Err(parked) => return Ok(parked),
        };
        let note = self.job_dir.join("rework-note.md");
        // The note goes away only when the pass advances, so a failed or parked run keeps it for the next one.
        let note_sent = !new_work || first_findings.as_ref() == Some(&note);
        // The time is read when the builder run returns, so the next round can tell if its cache expired.
        let ended_at = now().max(0.0) as u64;
        let session = run.session_id.clone().or(job.session_id.clone());
        let builder_last = session.clone().map(|id| factory_core::BuilderLast {
            task: job.builder_last.as_ref().map_or(job.task_index, |l| l.task),
            id,
            ended_at,
            end_ctx: run.end_ctx,
        });
        let session_model = self.session_model(&run, job.builder_session_model.clone());
        if run.stop_reason != StopReason::Failed {
            // A failed run reports no usable session, so the earlier session fields stay.
            self.update(|j| {
                j.builder_last = builder_last;
                j.builder_id = session;
                j.builder_session_model = session_model;
                Ok(())
            })?;
        }
        // The reply to the findings may hold push-back reasons, so keep it for the reviewer and the human.
        let reply = if new_work {
            None
        } else {
            self.save_builder_reply(job.round, &run.result_text)
        };
        if run.stop_reason != StopReason::Done {
            return self.park_stopped(&run, None);
        }
        if let Some(out) = self.park_if_blocked(&run, None)? {
            return Ok(out);
        }
        if self.repo.tip(&branch).map_err(git_err)? != tip_before {
            return self.park_with(
                ParkKind::BuilderCommitted,
                format!(
                    "builder committed on its own (the branch was at {} before the run)",
                    short_sha(&tip_before)
                ),
                Vec::new(),
            );
        }
        let wt = self.job_worktree(&job, &cwd, &base, &branch);
        let (subject, place) = if new_work {
            ("wip: build the plan".to_string(), String::new())
        } else {
            (
                format!("wip: fix round {}", job.round),
                format!(" in fix round {}", job.round),
            )
        };
        let head = match self.snapshot(&wt, &subject, &place, &tip_before)? {
            Snapshot::Made(head) => head,
            Snapshot::OffBranch(reason) => {
                return self.park_with(ParkKind::BuilderCommitted, reason, Vec::new())
            }
            Snapshot::Nothing => {
                if !new_work && job.fix_source.as_deref() == Some("checks") {
                    return self.nothing_changed_after_checks(
                        &job,
                        &base,
                        tip_before,
                        note_sent.then_some(note.as_path()),
                    );
                }
                // Work already on the branch goes to the reviewer with the builder's reason.
                if self.has_commits(&base, &tip_before)? {
                    self.ruling(
                        "builder changed nothing; it says the work is already on the branch",
                    )?;
                    if new_work {
                        self.save_builder_reply(job.round, &run.result_text);
                    }
                    if note_sent {
                        // The builder has seen the note and the pass advances, so it must not be sent again.
                        let _ = std::fs::remove_file(&note);
                    }
                    return self.finish_build(&job, &base, tip_before, None, true);
                }
                let why = if new_work {
                    "builder made no changes"
                } else {
                    "builder made no changes on resume"
                };
                let parts = self.nothing_changed_parts(job.fix_source.as_deref(), reply);
                return self.park_with(ParkKind::NothingChanged, why.to_string(), parts);
            }
        };
        let (file, label, fallback) = if new_work {
            (
                "build.md".to_string(),
                "build".to_string(),
                "Build the plan",
            )
        } else {
            (
                format!("round-{}.md", job.round),
                format!("fix round {}", job.round),
                "Address review findings",
            )
        };
        // A git error gives an empty file list, so the note never fails the stage.
        let files = self
            .repo
            .changed_paths(&tip_before, &head)
            .unwrap_or_default();
        self.save_commit_note(&file, &label, &run.result_text, fallback, &files)?;
        if note_sent {
            // The builder has seen the note and the pass advances, so it must not be sent again.
            let _ = std::fs::remove_file(&note);
        }
        self.finish_build(&job, &base, head, previous_head, false)
    }

    /// True when the branch holds commits above the base at `tip`.
    fn has_commits(&self, base: &str, tip: &str) -> Result<bool, EngineError> {
        let commits = self.repo.commits_above(base, tip).map_err(git_err)?;
        Ok(!commits.is_empty())
    }

    /// Parks a builder run that did not end done, in task `task` when it is a task run. A failed run
    /// already had its rerun, so `factory retry` builds again; other stop reasons need a rework.
    fn park_stopped(&self, run: &AgentRun, task: Option<u32>) -> Result<StageOutcome, EngineError> {
        let place = task.map_or(String::new(), |n| format!(" in task {n}"));
        if run.stop_reason != StopReason::Failed {
            return self.park_with(
                ParkKind::BuilderStopped,
                format!("builder stopped{place}: {:?}", run.stop_reason),
                builder_stop_parts(run),
            );
        }
        let error = crate::recover::error_line(run);
        let reason = if error.is_empty() {
            format!("builder stopped{place}: Failed")
        } else {
            format!("builder stopped{place}: Failed: {error}")
        };
        self.park_with_resume(
            ParkKind::BuilderStopped,
            reason,
            builder_stop_parts(run),
            Some(ResumeAt::Build),
        )
    }

    /// Evidence for a builder that changed nothing. A fix round for a review or a rework leads with the review and the risk.
    pub(crate) fn nothing_changed_parts(
        &self,
        fix_source: Option<&str>,
        reply: Option<String>,
    ) -> Vec<ParkPart> {
        let mut parts = if matches!(fix_source, Some("review" | "rework")) {
            self.lead_parts_for_card()
        } else {
            Vec::new()
        };
        let text = reply.as_deref().unwrap_or("The builder wrote no reply.");
        parts.push(ParkPart::new("Builder reply", "builder", text));
        parts
    }

    /// The findings file of a fix round. A rework note from the user wins over the round findings file.
    fn fix_findings(&self, job: &JobView) -> Result<PathBuf, EngineError> {
        let note = self.job_dir.join("rework-note.md");
        let findings = if note.exists() {
            note
        } else {
            self.job_dir.join(format!("changes-r{}.md", job.round))
        };
        if !findings.exists() {
            return Err(EngineError::Msg(format!(
                "missing findings file {}",
                findings.display()
            )));
        }
        Ok(findings)
    }

    /// The model of the builder session stored after a run: this run's model when it reported a session,
    /// else the model of the earlier session it keeps.
    pub(crate) fn session_model(
        &self,
        run: &factory_agent::AgentRun,
        earlier: Option<String>,
    ) -> Option<String> {
        if run.session_id.is_some() {
            Some(self.builder_model())
        } else {
            earlier
        }
    }

    /// Writes the builder's reply to a fix round as `builder-r{round}.md` in the job folder.
    /// Returns the saved text, or `None` when the reply is empty or the file cannot be written.
    fn save_builder_reply(&self, round: u32, reply: &str) -> Option<String> {
        let text: String = reply.trim().chars().take(REPLY_CAP).collect();
        if text.is_empty() {
            return None;
        }
        std::fs::write(self.job_dir.join(format!("builder-r{round}.md")), &text).ok()?;
        Some(text)
    }

    /// Appends the reply of task `n` to `builder-r{round}.md` under its own heading. A write error is dropped,
    /// because the reply is evidence and never stops the build.
    fn append_task_reply(&self, round: u32, n: u32, reply: &str) {
        use std::io::Write;
        let text: String = reply.trim().chars().take(REPLY_CAP).collect();
        let text = if text.is_empty() {
            "The builder wrote no reply."
        } else {
            text.as_str()
        };
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.job_dir.join(format!("builder-r{round}.md")))
            .and_then(|mut f| write!(f, "## Task {n}\n\n{text}\n\n"));
    }

    /// A fix round that started from failed checks changed nothing. The checks run again once: when they pass,
    /// the earlier failure did not reproduce and the unchanged head goes to the reviewer with the whole branch,
    /// else the job parks.
    fn nothing_changed_after_checks(
        &self,
        job: &JobView,
        base: &str,
        head: String,
        sent_note: Option<&Path>,
    ) -> Result<StageOutcome, EngineError> {
        let report = self.run_checks_now()?;
        if report.all_passed() {
            self.ruling(&format!(
                "fix round {} changed nothing and the checks now pass, the earlier failure did not reproduce",
                job.round
            ))?;
            if let Some(note) = sent_note {
                let _ = std::fs::remove_file(note);
            }
            return self.finish_build(job, base, head, None, true);
        }
        let first = report
            .failures()
            .first()
            .map_or_else(|| "a check".to_string(), |f| f.command.clone());
        let parts = part_from_file(&self.job_dir, "checks.md", "Checks")
            .into_iter()
            .collect();
        self.park_with(
            ParkKind::ChecksFailed,
            format!(
                "fix round {} changed nothing and the checks still fail: {first}",
                job.round
            ),
            parts,
        )
    }

    /// Creates the job worktree and records the branch and base. The git layer picks all three.
    fn start_worktree(&self, job: &JobView) -> Result<(PathBuf, String, String), EngineError> {
        // Refuse bad names before the worktree is created. `write_agents_json` checks them again.
        self.check_agent_names()?;
        let wt = self
            .repo
            .create_worktree(&self.repo.job_ref(&self.job_id, &job.slug))
            .map_err(git_err)?;
        let (path, base, branch) = (
            wt.path.to_string_lossy().to_string(),
            wt.base.clone(),
            wt.branch.clone(),
        );
        let (b, br) = (base.clone(), branch.clone());
        self.update(|j| {
            j.worktree = Some(path);
            j.branch = br;
            j.set_base(&b, false)
        })?;
        Ok((wt.path, base, branch))
    }

    pub(crate) fn check_agent_names(&self) -> Result<(), EngineError> {
        for f in &self.agent_files {
            if !is_agent_file_name(&f.name) {
                return Err(EngineError::Msg(format!(
                    "agent file name {:?} is not allowed, use factory-<name>.md",
                    f.name
                )));
            }
        }
        Ok(())
    }

    fn existing_worktree(&self, job: &JobView) -> Result<(PathBuf, String), EngineError> {
        let cwd = job
            .worktree
            .clone()
            .ok_or_else(|| EngineError::Msg("job has no worktree".into()))?;
        let base = job
            .base
            .clone()
            .ok_or_else(|| EngineError::Msg("job has no base".into()))?;
        Ok((cwd, base))
    }

    /// The worktree handle the git layer needs, built from the job record.
    pub(crate) fn job_worktree(
        &self,
        job: &JobView,
        cwd: &Path,
        base: &str,
        branch: &str,
    ) -> Worktree {
        Worktree {
            name: self.repo.job_ref(&self.job_id, &job.slug).dir_name(),
            path: cwd.to_path_buf(),
            branch: branch.to_string(),
            base: base.to_string(),
        }
    }

    /// Commits the builder's uncommitted work as one `wip:` snapshot on the job branch. `place` names the
    /// task or fix round in the park reason, and `tip_before` is the branch tip before the builder ran.
    fn snapshot(
        &self,
        wt: &Worktree,
        subject: &str,
        place: &str,
        tip_before: &str,
    ) -> Result<Snapshot, EngineError> {
        if !self.repo.head_is_on_branch(wt).map_err(git_err)? {
            let short = short_sha(tip_before);
            let at = self.repo.head_sha(wt).map_or(String::new(), |id| {
                format!(", HEAD is at {}", short_sha(&id))
            });
            return Ok(Snapshot::OffBranch(format!(
                "builder moved HEAD off the job branch{place} (the branch was at {short} before the run{at}); if the detached HEAD has commits, note its sha with `git rev-parse HEAD` first, then run `git checkout {}` in the job worktree (uncommitted changes stay), then `factory rework {}`",
                wt.branch, self.job_id
            )));
        }
        let staged = self.repo.stage_all(wt).map_err(git_err)?;
        if staged.is_empty() {
            return Ok(Snapshot::Nothing);
        }
        let committed = self.repo.commit_staged(wt, subject).map_err(git_err)?;
        let sha = committed.sha;
        if let Some(reason) = &committed.unsigned {
            self.ruling(&crate::merge::warn_unsigned("snapshot", &sha, reason))?;
        }
        tracing::info!(
            event = "commit.done",
            kind = "snapshot",
            sha = %sha,
            fallback = false,
            "snapshot commit made"
        );
        Ok(Snapshot::Made(sha))
    }

    /// Parks the job when the builder reply says BLOCKED or NEEDS_CONTEXT, before anything is committed.
    /// A reply without a usable status line counts as done, and a task run notes that in the ledger.
    fn park_if_blocked(
        &self,
        run: &factory_agent::AgentRun,
        task: Option<u32>,
    ) -> Result<Option<StageOutcome>, EngineError> {
        let status = match parse_builder_status(&run.result_text) {
            Some(status) => status,
            None => {
                if let Some(n) = task {
                    self.ruling(&format!(
                        "builder task {n}: no status line, treated as done"
                    ))?;
                }
                return Ok(None);
            }
        };
        let (what, why) = match &status {
            BuilderStatus::Blocked(why) => ("blocked", why),
            BuilderStatus::NeedsContext(why) => ("needs context", why),
            BuilderStatus::Done | BuilderStatus::DoneWithConcerns(_) => return Ok(None),
        };
        let first = why.split_whitespace().collect::<Vec<_>>().join(" ");
        let first: String = first.chars().take(300).collect();
        let place = task.map_or(String::new(), |n| format!(" in task {n}"));
        let reason = format!("builder {what}{place}: {first}");
        self.park_with(
            ParkKind::BuilderBlocked,
            reason,
            builder_blocked_parts(&status, run),
        )
        .map(Some)
    }

    /// Writes the builder's `Ruling:` lines and its concerns to the ledger, so the reviewer can read them.
    fn note_builder_words(&self, n: u32, reply: &str) -> Result<(), EngineError> {
        for text in builder_rulings(reply) {
            self.ruling(&format!("builder task {n}: {text}"))?;
        }
        if let BuilderStatus::DoneWithConcerns(text) = builder_status(reply) {
            let folded = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let folded: String = folded.chars().take(600).collect();
            if !folded.is_empty() {
                self.ruling(&format!("builder task {n} concerns: {folded}"))?;
            }
        }
        Ok(())
    }

    /// A hook that saves the builder session of task `task` on the board while the run goes on.
    /// It uses its own store, because the stream thread calls it. A failed write is logged and dropped.
    fn session_hook(&self, task: u32, tip: &str) -> SessionHook {
        let board_path = self.board_path.clone();
        let job_id = self.job_id.clone();
        let wait = self.lock_wait;
        let tip = tip.to_string();
        SessionHook::new(move |id| {
            let saved = BoardStore::new(&board_path, wait).update_job(&job_id, |j| {
                j.task_session = Some(TaskSession {
                    task,
                    id: id.to_string(),
                    tip: tip.clone(),
                });
                Ok(())
            });
            if let Err(e) = saved {
                tracing::warn!(event = "builder.session_save_failed", job_id = %job_id, task, msg = %e);
            }
        })
    }

    /// Forgets the saved builder session once a builder run has returned.
    fn clear_task_session(&self) -> Result<(), EngineError> {
        self.update(|j| {
            j.task_session = None;
            Ok(())
        })
    }

    /// Runs the agent of the next plan task. After the last task it hands over to review.
    fn build_task(&self, job: &JobView, tasks: &[PlanTask]) -> Result<StageOutcome, EngineError> {
        let Some(task) = tasks.get(job.task_index as usize) else {
            return Err(EngineError::Msg("task index is past the plan".into()));
        };
        let started = std::time::Instant::now();
        let fresh = job.worktree.is_none();
        let (cwd, base, branch) = if fresh {
            self.start_worktree(job)?
        } else {
            let (cwd, base) = self.existing_worktree(job)?;
            (cwd, base, job.branch.clone())
        };
        if fresh {
            self.ruling(&format!("per-task builders, {} tasks", tasks.len()))?;
        }
        if let Some(out) = self.pre_build_setup(&cwd, &base, &branch)? {
            return Ok(out);
        }
        let tip = self.repo.tip(&branch).map_err(git_err)?;
        let earlier = self.repo.log_oneline(&base, &tip).map_err(git_err)?;
        let saved = saved_session(job, task.n, &tip);
        let note_path = self.job_dir.join("rework-note.md");
        let note = std::fs::read_to_string(&note_path).ok();
        let carry = carry_decision(&CarryInput {
            enabled: self.config.builder_carry_session,
            max_ctx: self.config.builder_carry_max_ctx,
            idle_limit: carry_idle_limit(self.config.cache_ttl.as_deref()),
            last: job.builder_last.as_ref(),
            task_n: task.n,
            now: now().max(0.0) as u64,
            rework_note: note.is_some(),
            saved: saved.is_some(),
            codex: self.config.agent_cli() == "codex",
        });
        let how = match (&saved, &carry) {
            (Some(_), _) => "resumed".to_string(),
            (None, Carry::Yes { .. }) => "continued".to_string(),
            (None, Carry::No { reason }) if self.config.builder_carry_session => {
                format!("fresh ({reason})")
            }
            (None, Carry::No { .. }) => "fresh".to_string(),
        };
        self.ledger_task(
            task.n,
            TaskState::Dispatched,
            &format!("BASE {base}, {}, {how}", self.builder_model()),
        )?;
        tracing::info!(
            event = "task.start",
            task = task.n,
            title = %factory_telemetry::cap_message(&one_line(&task.title)),
            how = %how,
            model = %self.builder_model(),
            of = tasks.len() as u32,
            msg = %format!("task {} started", task.n)
        );
        let carried = match &carry {
            Carry::Yes { id } if saved.is_none() => Some(id.clone()),
            _ => None,
        };
        let mut spec = match (&saved, &carried) {
            (Some(id), _) => self.builder_task_resume_spec(&cwd, task, id),
            (None, Some(id)) => self.builder_task_carry_spec(&cwd, task, id, &base, &tip),
            (None, None) => self.builder_task_spec(job, &cwd, task, &base, &tip, &earlier),
        };
        if let Some(text) = &note {
            spec.prompt
                .push_str(&format!("\nA note from the user for this task:\n{text}\n"));
        }
        spec.on_session = Some(self.session_hook(task.n, &tip));
        let drop_saved = saved.is_none() && job.task_session.is_some();
        if drop_saved || job.builder_last.is_some() {
            // A saved session of another task or an older tip is dropped, and the last
            // builder record is cleared because a new builder is about to run.
            self.update(|j| {
                if drop_saved {
                    j.task_session = None;
                }
                j.builder_last = None;
                Ok(())
            })?;
        }
        // A rerun, such as after a missing transcript, is a fresh builder on the worktree as it is.
        let rerun = |_: &AgentRun| {
            let mut spec = self.builder_task_spec(job, &cwd, task, &base, &tip, &earlier);
            if let Some(text) = &note {
                spec.prompt
                    .push_str(&format!("\nA note from the user for this task:\n{text}\n"));
            }
            spec.on_session = Some(self.session_hook(task.n, &tip));
            spec
        };
        let mut before_rerun = || {
            self.clear_task_session()?;
            let again = match (&saved, &carried) {
                (Some(_), _) => "fresh",
                (None, Some(_)) => "fresh (carry failed)",
                (None, None) => return Ok(()),
            };
            self.ledger_task(
                task.n,
                TaskState::Dispatched,
                &format!("BASE {base}, {}, {again}", self.builder_model()),
            )
        };
        let run = match self.run_builder_recovering(
            spec,
            &rerun,
            &mut before_rerun,
            &cwd,
            Some(task.n),
        )? {
            Ok(run) => run,
            Err(parked) => {
                self.clear_task_session()?;
                return Ok(parked);
            }
        };
        // The time is read when the last builder run returns, before checks and the snapshot.
        let ended_at = crate::ports::now() as u64;
        self.clear_task_session()?;
        if run.stop_reason != StopReason::Done {
            return self.park_stopped(&run, Some(task.n));
        }
        if let Some(out) = self.park_if_blocked(&run, Some(task.n))? {
            return Ok(out);
        }
        if self.repo.tip(&branch).map_err(git_err)? != tip {
            return self.park_with(
                ParkKind::BuilderCommitted,
                format!(
                    "builder committed on its own in task {} (the branch was at {} before the run)",
                    task.n,
                    short_sha(&tip)
                ),
                Vec::new(),
            );
        }
        let wt = self.job_worktree(job, &cwd, &base, &branch);
        let subject = snapshot_subject(task.n, &task.title);
        let place = format!(" in task {}", task.n);
        let (new_tip, changed) = match self.snapshot(&wt, &subject, &place, &tip)? {
            Snapshot::Made(sha) => (sha, true),
            Snapshot::OffBranch(reason) => {
                return self.park_with(ParkKind::BuilderCommitted, reason, Vec::new())
            }
            // Work that earlier tasks already committed lets the task advance on the unchanged tip.
            Snapshot::Nothing if self.has_commits(&base, &tip)? => {
                self.ruling(&format!(
                    "task {} changed nothing; it says the work is already on the branch",
                    task.n
                ))?;
                self.append_task_reply(job.round, task.n, &run.result_text);
                (tip.clone(), false)
            }
            Snapshot::Nothing => {
                return self.park_with(
                    ParkKind::NothingChanged,
                    format!("task {} changed nothing", task.n),
                    Vec::new(),
                )
            }
        };
        if changed {
            // A git error gives an empty file list, so the note never fails the task.
            let files = self.repo.changed_paths(&tip, &new_tip).unwrap_or_default();
            self.save_commit_note(
                &format!("task-{}.md", task.n),
                &format!("task {}", task.n),
                &run.result_text,
                &task.title,
                &files,
            )?;
        }
        let short = short_sha(&new_tip).to_string();
        self.ledger_task(task.n, TaskState::ImplementerDone, &short)?;
        tracing::info!(
            event = "task.end",
            task = task.n,
            sha = %new_tip,
            of = tasks.len() as u32,
            duration_ms = started.elapsed().as_millis() as u64,
            msg = %format!("task {} done", task.n)
        );
        self.note_builder_words(task.n, &run.result_text)?;
        let session = run.session_id.clone().or(job.session_id.clone());
        let builder_last = session.clone().map(|id| factory_core::BuilderLast {
            task: task.n,
            id,
            ended_at,
            end_ctx: run.end_ctx,
        });
        if note.is_some() {
            // The builder has seen the note and the task advances, so it must not be sent again.
            let _ = std::fs::remove_file(&note_path);
        }
        let next = job.task_index + 1;
        let last = next as usize >= tasks.len();
        let session_model = self.session_model(&run, job.builder_session_model.clone());
        self.update(|j| {
            j.builder_last = builder_last;
            j.builder_id = session;
            j.builder_session_model = session_model;
            j.task_index = next;
            j.task_session = None;
            Ok(())
        })?;
        if !last {
            return Ok(StageOutcome::Advanced(Stage::Build));
        }
        if changed {
            self.finish_build(job, &base, new_tip, job.head.clone(), false)
        } else {
            // Only a round whose branch tip equals the head of the previous round changed nothing.
            let no_change = job.head.as_deref() == Some(new_tip.as_str());
            if no_change {
                self.finish_build(job, &base, new_tip, None, true)
            } else {
                self.finish_build(job, &base, new_tip, job.head.clone(), false)
            }
        }
    }

    /// Recovers a job an older driver stopped in the middle of its batch commit. The branch either still
    /// holds the snapshot, was reset to the base with the work staged, or holds the finished commits.
    /// Any other state parks, because guessing could lose work.
    fn resume_old_batch(&self, job: &JobView) -> Result<StageOutcome, EngineError> {
        let snapshot = job
            .batch_snapshot
            .clone()
            .ok_or_else(|| EngineError::Msg("no pending batch commit".into()))?;
        let (cwd, base) = self.existing_worktree(job)?;
        let branch = job.branch.clone();
        let wt = self.job_worktree(job, &cwd, &base, &branch);
        let tip = self.repo.tip(&branch).map_err(git_err)?;
        if tip == snapshot {
            let ruling = format!(
                "old batch commit skipped, continuing at {}",
                short_sha(&tip)
            );
            return self.continue_old_batch(job, &base, tip, &ruling);
        }
        if tip == base {
            self.repo.stage_all(&wt).map_err(git_err)?;
            if !self.repo.staged_tree_is(&wt, &snapshot).map_err(git_err)? {
                let reason = format!(
                    "the worktree does not match the old batch snapshot {}; restore the files, then factory rework {}",
                    short_sha(&snapshot),
                    self.job_id
                );
                return self.park_with(ParkKind::CommitFailed, reason, Vec::new());
            }
            // The files already match the snapshot, so only the branch and the index move.
            self.repo.reset_soft(&wt, &snapshot).map_err(git_err)?;
            let ruling = format!(
                "old batch commit skipped, continuing at {}",
                short_sha(&snapshot)
            );
            return self.continue_old_batch(job, &base, snapshot, &ruling);
        }
        if self.batch_already_committed(&base, &tip, &snapshot)? {
            // The old committer finished and the driver stopped before it cleared the flag.
            let ruling = format!(
                "old batch commit already done, the branch is at {}",
                short_sha(&tip)
            );
            return self.continue_old_batch(job, &base, tip, &ruling);
        }
        let short = short_sha(&base);
        let reason = format!(
            "the branch moved during the batch commit; run `git reset --soft {short}` in the job worktree, then `factory rework {}`",
            self.job_id
        );
        self.park_with(ParkKind::CommitFailed, reason, Vec::new())
    }

    /// True when the tip holds the snapshot work as real commits: above the base, no `wip:` subject, same tree.
    fn batch_already_committed(
        &self,
        base: &str,
        tip: &str,
        snapshot: &str,
    ) -> Result<bool, EngineError> {
        if !self.repo.is_ancestor(base, tip).map_err(git_err)? {
            return Ok(false);
        }
        let commits = self.repo.commits_above(base, tip).map_err(git_err)?;
        if commits.iter().any(|c| c.subject.starts_with("wip:")) {
            return Ok(false);
        }
        self.repo.same_tree(tip, snapshot).map_err(git_err)
    }

    /// A rework note that the old batch recovery left unread must not displace the findings of a later fix
    /// round. Its text goes to the ledger and the file is removed.
    fn keep_unsent_note(&self) -> Result<(), EngineError> {
        let path = self.job_dir.join("rework-note.md");
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Ok(());
        };
        let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let kept: String = one_line.chars().take(300).collect();
        self.ruling(&format!(
            "rework note not sent to a builder because the old batch recovery ran no builder: {kept}"
        ))?;
        let _ = std::fs::remove_file(&path);
        Ok(())
    }

    /// Ends the recovery of an old batch: the ruling, the unsent note, a cleared flag, then the usual build finish.
    fn continue_old_batch(
        &self,
        job: &JobView,
        base: &str,
        head: String,
        ruling: &str,
    ) -> Result<StageOutcome, EngineError> {
        self.ruling(ruling)?;
        self.keep_unsent_note()?;
        self.update(|j| {
            j.batch_snapshot = None;
            Ok(())
        })?;
        self.finish_build(job, base, head, job.head.clone(), false)
    }

    /// Checks the diff cap, records the head and moves the job to review. `no_change` marks a round whose
    /// builder changed nothing, so the review shows the whole branch and the builder's reply.
    fn finish_build(
        &self,
        job: &JobView,
        base: &str,
        head: String,
        previous_head: Option<String>,
        no_change: bool,
    ) -> Result<StageOutcome, EngineError> {
        let from = self.range_start(base, &head)?;
        let info = self
            .repo
            .diff_to_files(&from, &head, &self.job_dir)
            .map_err(git_err)?;
        // The builder ran and committed, so its line comes before the cap can park the job.
        if no_change {
            self.gate(
                GateKey::Builder,
                GateResult::Note,
                "no change, work already on the branch",
            );
        } else {
            self.gate(GateKey::Builder, GateResult::Pass, &self.task_detail());
        }
        let cap = self.config.diff_cap_lines as usize;
        if info.changed_lines() > cap {
            let reason = format!(
                "diff has {} changed lines, the cap is {cap}",
                info.changed_lines()
            );
            // The new head is not recorded yet, so the stat comes from the diff computed above.
            let mut parts = vec![ParkPart::new("Why it stopped", "driver", &reason)];
            if let Ok(stat) = std::fs::read_to_string(&info.stat) {
                parts.push(ParkPart::new("Changed files", "diff stat", &stat));
            }
            return self.park_with(ParkKind::DiffTooLarge, reason, parts);
        }
        let h = head.clone();
        self.update(|j| {
            j.prev_head = previous_head;
            j.head = Some(h);
            j.no_change_round = no_change.then_some(job.round);
            crate::ports::set_stage_logged(j, Stage::Review, None, false, now())
        })?;
        self.ruling(&format!("head of round {} is {head}", job.round))?;
        let (result, detail) = cap_gate(info.changed_lines(), cap);
        self.gate(GateKey::DiffCap, result, &detail);
        Ok(StageOutcome::Advanced(Stage::Review))
    }

    /// "fix round n" after the first round, else "task k of n" for a per-task job, else "whole plan".
    fn task_detail(&self) -> String {
        let tasks = parse_tasks(&std::fs::read_to_string(&self.plan_file).unwrap_or_default());
        let job = self.job().ok();
        let round = job.as_ref().map_or(1, |j| j.round);
        let done = job.map_or(0, |j| j.task_index as usize);
        if round > 1 {
            format!("fix round {round}")
        } else if tasks.is_empty() || done == 0 {
            "whole plan".to_string()
        } else {
            format!("task {} of {}", done.min(tasks.len()), tasks.len())
        }
    }

    /// The directory of the worktree, or an error when the job has none yet.
    pub(crate) fn worktree(&self) -> Result<PathBuf, EngineError> {
        self.job()?
            .worktree
            .ok_or_else(|| EngineError::Msg("job has no worktree".into()))
    }
}

/// The `diff-cap` line: a note from 80% of the cap, else a pass.
fn cap_gate(changed: usize, cap: usize) -> (GateResult, String) {
    let detail = format!("{changed} / {cap} lines");
    if cap > 0 && changed * 5 >= cap * 4 {
        (GateResult::Note, format!("{detail}, close to the cap"))
    } else {
        (GateResult::Pass, detail)
    }
}

pub fn build_stage(e: &Engine) -> Result<StageOutcome, EngineError> {
    e.build_stage()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cap_gate_notes_a_diff_close_to_the_cap() {
        assert_eq!(
            cap_gate(3199, 4000),
            (GateResult::Pass, "3199 / 4000 lines".to_string())
        );
        for changed in [3200, 4000] {
            let (result, detail) = cap_gate(changed, 4000);
            assert_eq!(result, GateResult::Note);
            assert!(detail.ends_with(", close to the cap"), "{detail}");
        }
        assert_eq!(cap_gate(0, 0).0, GateResult::Pass);
    }
}
