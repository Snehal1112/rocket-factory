use crate::error::CoreError;
use crate::fsutil::write_atomic;
use crate::park::ParkKind;
use crate::stage::Stage;
use crate::verdict::REVIEW_ROLES;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReviewState {
    Pending,
    Running,
    Pass,
    Changes,
    Skipped,
    /// The reviewer run failed or stalled before it gave a verdict. It counts as no verdict yet.
    Failed,
    /// A state this version does not know, such as one a newer binary wrote. It counts as no verdict.
    #[serde(other)]
    Unknown,
}

/// Token totals of one job, summed over its agent runs. New in v3, absent in v1 boards.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobTokens {
    pub input: u64,
    pub cache_creation: u64,
    pub output: u64,
    pub cache_read: u64,
}

impl JobTokens {
    pub fn is_zero(&self) -> bool {
        *self == JobTokens::default()
    }

    /// Adds one run. Saturates instead of overflowing.
    pub fn add(&mut self, input: u64, cache_creation: u64, output: u64, cache_read: u64) {
        self.input = self.input.saturating_add(input);
        self.cache_creation = self.cache_creation.saturating_add(cache_creation);
        self.output = self.output.saturating_add(output);
        self.cache_read = self.cache_read.saturating_add(cache_read);
    }

    /// The number the budget is measured in, see `weighted_tokens`.
    pub fn weighted(&self) -> u64 {
        crate::budget::weighted_tokens(
            self.input,
            self.cache_creation,
            self.output,
            self.cache_read,
        )
    }
}

/// One job in `board.json`. Field names match the v1 file so `factory-server` keeps working.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub dir: String,
    pub slug: String,
    pub created: String,
    pub feature: String,
    pub branch: String,
    #[serde(default)]
    pub worktree: Option<String>,
    #[serde(default)]
    pub builder_id: Option<String>,
    #[serde(default)]
    pub base: Option<String>,
    #[serde(default)]
    pub head: Option<String>,
    pub stage: Stage,
    pub round: u32,
    #[serde(default)]
    pub reason: Option<String>,
    pub stage_since: f64,
    pub reviews: BTreeMap<String, ReviewState>,
    /// Model override for this job. New in v3, absent in v1 boards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The head before the latest fix round. New in v3, absent in v1 boards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prev_head: Option<String>,
    /// The last head that every reviewer gave a verdict on. Absent in older boards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_head: Option<String>,
    /// Summed agent token usage. New in v3, absent in v1 boards.
    #[serde(default, skip_serializing_if = "JobTokens::is_zero")]
    pub tokens: JobTokens,
    /// How many times main was merged into the job branch. New in v3, absent in v1 boards.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub syncs: u32,
    /// Position in a plan series. New in v3, absent in v1 boards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series: Option<SeriesPos>,
    /// The driver that owns the job right now. New in v3, absent in v1 boards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lease: Option<Lease>,
    /// True once the job was cancelled by the user. New in v3.
    #[serde(default, skip_serializing_if = "is_false")]
    pub cancelled: bool,
    /// True once the worktree and branch were removed. New in v3.
    #[serde(default, skip_serializing_if = "is_false")]
    pub cleaned: bool,
    /// Every stage the job entered, in order. The dashboard reads it for durations.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stage_history: Vec<StageEntry>,
    /// The weighted token budget this job was created with. The dashboard reads it for the budget bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_weighted: Option<u64>,
    /// GitHub issues this job works on, as numbers. New in this series, absent in older boards.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<u32>,
    /// How many plan tasks have a finished, committed builder run. New in plan 09.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub task_index: u32,
    /// Why the job is parked, see `ParkKind::as_str`. New in the failure details series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub park_kind: Option<String>,
    /// Unix seconds the job parked. New in the failure details series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub park_at: Option<u64>,
    /// One line that says why the job parked, at most 160 characters. New in the park reasons series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub park_summary: Option<String>,
    /// The stage a retry continues from while parked. New in the retry-at-parked-stage series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub park_resume: Option<crate::park::ResumeAt>,
    /// The tip of the snapshot commits while the batch commit of the job is pending. New in the cost reduction series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_snapshot: Option<String>,
    /// The cost estimate made when the job was created. New in the cost report series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimate: Option<crate::cost::Estimate>,
    /// What started the latest fix round, `checks` or `review`. New in the approve review series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix_source: Option<String>,
    /// The stronger builder model a later fix round runs on. New in the builder escalation series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escalated_model: Option<String>,
    /// The model the stored builder session ran on. New in the builder escalation series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builder_session_model: Option<String>,
    /// Why the job waits for the machine, for the dashboard. New in the builder recovery series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_wait: Option<String>,
    /// The round whose builder changed nothing. New in the builder recovery series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_change_round: Option<u32>,
    /// A warning about the job's spec, for the dashboard. New in the draft cards series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec_warning: Option<String>,
    /// The builder session of the running task, saved while the builder runs. New in the crash resume series, absent in older boards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_session: Option<TaskSession>,
    /// The last finished task builder, used to decide a session carry. New in the builder task resume series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builder_last: Option<BuilderLast>,
    /// The agent provider of the latest run, `claude` or `codex`. Absent means `claude`. New in the Codex series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// The latest code review of the job. New in the act-on-review-findings series, absent in older boards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_review: Option<LastReview>,
    /// The `round` value when the latest rework started, so fix rounds count from there. New in the act-on-review-findings series, absent in older boards.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rework_base: u32,
    /// The head and commands of the last passing checks run, so the final gate can reuse it. Absent when the last run failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks_pass: Option<ChecksPass>,
    /// The GitHub issue number this job fixes for the issue queue. Absent for every other job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intake_issue: Option<u32>,
    /// The Notion page id this job builds for the card queue. Absent for every other job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intake_card: Option<String>,
}

/// The last finished builder of the job, a task or fix builder, used to decide a carry or a fresh fix builder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuilderLast {
    /// The plan task number, as in `### Task N`.
    pub task: u32,
    /// The `claude` session id.
    pub id: String,
    /// Unix time in seconds when the builder run returned.
    pub ended_at: u64,
    /// The context size at the end of the run, in tokens.
    pub end_ctx: u64,
}

/// The builder session of the plan task that is running now. Only a crash leaves it on the board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSession {
    /// The plan task number, as in `### Task N`.
    pub task: u32,
    /// The `claude` session id.
    pub id: String,
    /// The branch tip when the task started.
    pub tip: String,
}

/// One stage change, with the unix time in seconds it happened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageEntry {
    pub stage: Stage,
    pub at: f64,
}

/// A time-limited claim on a job, so two drivers never work on one job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lease {
    pub owner: String,
    pub expires: f64,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Where a job sits in a series of plans.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeriesPos {
    pub plan_file: String,
    pub index: u32,
    pub total: u32,
    /// The id of the series, `S1`, `S2` and so on. All jobs of one series share it. Absent in series
    /// made before the plans got their jobs up front.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// A passing checks run: the head it ran on and the commands it ran, in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecksPass {
    pub head: String,
    pub commands: Vec<String>,
}

/// True when `text` is a full commit id: 40 hexadecimal characters, in either case.
pub fn is_full_sha(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The flags of an approve request, as far as the approve rule reads them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ApproveFlags {
    pub without_review: bool,
    pub waive: bool,
    pub override_checks: bool,
}

/// The latest code review of a job. New in the act-on-review-findings series, absent in older boards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastReview {
    /// The job round the review ran in.
    pub round: u32,
    /// `approve`, `changes` or `missing`.
    pub verdict: String,
    /// Open `[blocker]` lines in the review file.
    pub blockers: u32,
    /// The review file's bare name in the job folder, for example `review-code-r2.md` or
    /// `review-code-r1-sync1.md`.
    pub file: String,
    /// What started the review: `build`, `checks`, `review`, `rework` or `sync`.
    pub source: String,
}

impl LastReview {
    /// The review file in `job_dir`. Only the last component of `file` is joined, so a hand-edited
    /// board cannot point outside the job folder. `None` when `file` has no file name.
    pub fn path_in(&self, job_dir: &Path) -> Option<PathBuf> {
        let name = Path::new(&self.file).file_name()?;
        Some(job_dir.join(name))
    }
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Job {
    /// A fresh job in the `spec` stage. v3 has one reviewer, so only the `code` role exists.
    pub fn new(id: &str, dir: &str, slug: &str, created: &str, feature: &str, now: f64) -> Job {
        let mut reviews = BTreeMap::new();
        reviews.insert("code".to_string(), ReviewState::Pending);
        Job {
            id: id.to_string(),
            dir: dir.to_string(),
            slug: slug.to_string(),
            created: created.to_string(),
            feature: feature.to_string(),
            branch: format!("factory/{id}-{slug}"),
            worktree: None,
            builder_id: None,
            base: None,
            head: None,
            stage: Stage::Spec,
            round: 0,
            reason: None,
            stage_since: now,
            reviews,
            model: None,
            prev_head: None,
            reviewed_head: None,
            tokens: JobTokens::default(),
            syncs: 0,
            series: None,
            lease: None,
            cancelled: false,
            cleaned: false,
            stage_history: vec![StageEntry {
                stage: Stage::Spec,
                at: now,
            }],
            budget_weighted: None,
            issues: Vec::new(),
            task_index: 0,
            park_kind: None,
            park_at: None,
            park_summary: None,
            park_resume: None,
            batch_snapshot: None,
            estimate: None,
            fix_source: None,
            escalated_model: None,
            builder_session_model: None,
            machine_wait: None,
            no_change_round: None,
            spec_warning: None,
            task_session: None,
            builder_last: None,
            provider: None,
            last_review: None,
            rework_base: 0,
            checks_pass: None,
            intake_issue: None,
            intake_card: None,
        }
    }

    /// True when the issue queue or the card queue made this job.
    pub fn is_intake(&self) -> bool {
        self.intake_issue.is_some() || self.intake_card.is_some()
    }

    /// True when the latest code review asked for changes.
    pub fn changes_open(&self) -> bool {
        self.last_review
            .as_ref()
            .is_some_and(|r| r.verdict == "changes")
    }

    /// The refusal that approve gives while the latest code review has open blockers. It is reached
    /// only while `changes_open()` holds, so a `last_review` exists and its round is 1 or more.
    pub fn changes_open_message(&self) -> String {
        let (blockers, round, file) = self
            .last_review
            .as_ref()
            .map_or((0, 0, ""), |r| (r.blockers, r.round, r.file.as_str()));
        format!(
            "job {} has {blockers} open review blockers from round {round} ({file}): use {}, cancel, or approve --waive \"<reason>\" to merge anyway",
            self.id,
            self.rework_hint()
        )
    }

    /// The refusal that approve gives while review blockers are open and a required role has no
    /// verdict. No flag gets past it, so it offers neither `--waive` nor `--without-review`.
    pub fn waive_blocked_message(&self) -> String {
        let (blockers, round, file) = self
            .last_review
            .as_ref()
            .map_or((0, 0, ""), |r| (r.blockers, r.round, r.file.as_str()));
        format!(
            "job {} has {blockers} open review blockers from round {round} ({file}) and no {} review yet: use {}, or cancel",
            self.id,
            self.missing_reviews().join(" and "),
            self.rework_hint()
        )
    }

    /// The command a refusal offers instead of a plain rework. A park with a resume stage is not
    /// a builder problem, so retry or a forced rework replaces `rework`.
    fn rework_hint(&self) -> String {
        let keeps_rework = self
            .park_kind
            .as_deref()
            .and_then(ParkKind::from_name)
            .is_some_and(ParkKind::keeps_rework);
        if keeps_rework {
            return "rework".to_string();
        }
        match self.park_resume {
            None => "rework".to_string(),
            Some(
                crate::park::ResumeAt::Build
                | crate::park::ResumeAt::Review
                | crate::park::ResumeAt::Rereview,
            ) => {
                format!("factory retry {}", self.id)
            }
            Some(crate::park::ResumeAt::Merge | crate::park::ResumeAt::Sync) => {
                format!("factory rework {} --force <note>", self.id)
            }
        }
    }

    /// True when the latest review ended without a usable verdict.
    fn last_review_missing(&self) -> bool {
        self.last_review
            .as_ref()
            .is_some_and(|r| r.verdict == "missing")
    }

    /// The refusal for an approve made on the commit `seen`, or `None` when the job still has it.
    /// A job with no head has no commit to approve, so a sent head is refused. The heads compare
    /// without case.
    pub fn moved_refusal(&self, seen: &str) -> Option<String> {
        let short = |sha: &str| sha.get(..7).unwrap_or(sha).to_string();
        let Some(head) = self.head.as_deref() else {
            return Some(format!(
                "job {} has no commit, but you approved {}, look at it again",
                self.id,
                short(seen)
            ));
        };
        if head.eq_ignore_ascii_case(seen) {
            return None;
        }
        Some(format!(
            "job {} moved from {} to {} since you approved it, look at it again",
            self.id,
            short(seen),
            short(head)
        ))
    }

    /// The reason approve is refused for this job, or `None` when it is allowed. CLI and API share it.
    pub fn approve_refusal(&self, flags: ApproveFlags) -> Option<String> {
        let ApproveFlags {
            without_review,
            waive,
            override_checks,
        } = flags;
        let parked = self.stage == Stage::NeedsHuman;
        let park_kind = self.park_kind.as_deref().filter(|_| parked);
        if parked
            && self.park_resume == Some(crate::park::ResumeAt::Build)
            && park_kind == Some("series-waiting")
        {
            return Some(format!(
                "job {} waits for an earlier plan of its series: use factory retry {} after it merges, or cancel",
                self.id, self.id
            ));
        }
        if park_kind == Some("setup-failed") {
            return Some(format!(
                "job {} stopped on a failed setup and has no work to merge: use factory retry {}, rework, or cancel",
                self.id, self.id
            ));
        }
        if park_kind == Some("builder-tampered") {
            return Some(format!(
                "job {} stopped because the builder changed a protected file, and that work was not committed: use rework, or cancel",
                self.id
            ));
        }
        if park_kind == Some("checks-failed") {
            return self.checks_failed_refusal(override_checks, waive);
        }
        if override_checks {
            return Some(format!(
                "job {} did not stop on failed checks, so there is nothing to override",
                self.id
            ));
        }
        // A waiver covers code findings only, never a review that has no verdict.
        if self.changes_open() && self.review_missing() {
            return Some(self.waive_blocked_message());
        }
        if waive && !self.changes_open() {
            return Some(format!(
                "job {} has no open review findings to waive",
                self.id
            ));
        }
        if self.changes_open() && !waive {
            return Some(self.changes_open_message());
        }
        if self.stage == Stage::NeedsHuman && !without_review {
            if self.last_review_missing() {
                let round = self.last_review.as_ref().map_or(0, |r| r.round);
                return Some(format!(
                    "job {} review did not finish in round {round}: use {}, cancel, or approve --without-review to merge anyway",
                    self.id,
                    self.rework_hint()
                ));
            }
            if self.review_missing() && !self.changes_open() {
                return Some(self.review_missing_message());
            }
        }
        None
    }

    /// The approve rule for a job parked on failed checks. An override accepts the failed checks and
    /// a review that has not run, but open review blockers also need a waiver.
    fn checks_failed_refusal(&self, override_checks: bool, waive: bool) -> Option<String> {
        let open = self.changes_open();
        if !override_checks {
            let both = if open { " --waive \"<reason>\"" } else { "" };
            return Some(format!(
                "job {} stopped on failed checks: use rework, or approve --override \"<reason>\"{both} to merge anyway",
                self.id
            ));
        }
        match (open, waive) {
            (true, true) | (false, false) => None,
            (false, true) => Some(format!(
                "job {} has no open review findings to waive",
                self.id
            )),
            (true, false) => {
                let (blockers, round, file) = self
                    .last_review
                    .as_ref()
                    .map_or((0, 0, ""), |r| (r.blockers, r.round, r.file.as_str()));
                Some(format!(
                    "job {} has {blockers} open review blockers from round {round} ({file}): add --waive \"<reason>\" to approve --override, or use rework",
                    self.id
                ))
            }
        }
    }

    /// The refusal that approve gives for a needs-human job without a review verdict. CLI and API share it.
    pub fn review_missing_message(&self) -> String {
        format!(
            "job {} has no {} review yet (the checks never passed or the reviewer never ran): use {}, or approve --without-review to merge anyway",
            self.id,
            self.missing_reviews().join(" and "),
            self.rework_hint()
        )
    }

    /// The roles with no verdict yet, in `REVIEW_ROLES` order. `code` is always required, so it counts
    /// when absent. Another role counts only when the job holds it. Gate keys never count.
    pub fn missing_reviews(&self) -> Vec<&'static str> {
        REVIEW_ROLES
            .into_iter()
            .filter(|role| match self.reviews.get(*role) {
                Some(ReviewState::Pass | ReviewState::Changes | ReviewState::Skipped) => false,
                Some(_) => true,
                None => *role == "code",
            })
            .collect()
    }

    /// True when a required role has no verdict yet: pending, running, failed or absent. Such a job was never reviewed.
    pub fn review_missing(&self) -> bool {
        !self.missing_reviews().is_empty()
    }

    pub fn set_review(&mut self, role: &str, state: ReviewState) {
        self.reviews.insert(role.to_string(), state);
    }

    /// Gives the job one `Pending` entry per role and leaves the other keys alone.
    pub fn set_reviewers(&mut self, roles: &[String]) {
        self.reviews
            .retain(|key, _| !REVIEW_ROLES.contains(&key.as_str()));
        for role in roles {
            self.set_review(role, ReviewState::Pending);
        }
    }

    /// Sets the roles back to `Pending` and removes the gate keys.
    pub fn reset_reviews(&mut self) {
        self.reviews
            .retain(|key, _| REVIEW_ROLES.contains(&key.as_str()));
        for state in self.reviews.values_mut() {
            *state = ReviewState::Pending;
        }
    }

    /// Moves the job to a stage. The reason is kept only for needs-human.
    /// A cancelled job refuses every move except to needs-human, even with `force`.
    /// Nothing changes when the move is refused.
    pub fn set_stage(
        &mut self,
        to: Stage,
        reason: Option<&str>,
        force: bool,
        now: f64,
    ) -> Result<(), CoreError> {
        if self.cancelled && to != Stage::NeedsHuman {
            return Err(CoreError::Cancelled);
        }
        Stage::check_move(self.stage, to, force)?;
        self.apply_move(to, reason, now);
        Ok(())
    }

    /// Leaves needs-human for build, review or approve. This is the only move out of
    /// needs-human without `force`. Nothing changes when the move is refused.
    pub fn resume(&mut self, to: Stage, now: f64) -> Result<(), CoreError> {
        if self.cancelled {
            return Err(CoreError::Cancelled);
        }
        if self.stage != Stage::NeedsHuman
            || !matches!(to, Stage::Build | Stage::Review | Stage::Approve)
        {
            return Err(CoreError::StageMove {
                from: self.stage,
                to,
            });
        }
        self.apply_move(to, None, now);
        Ok(())
    }

    /// The stage the job was in before its last park, from `stage_history`. `None` when the job
    /// is not in needs-human or has no earlier entry. It reports the stage, not who approved,
    /// because an auto-merge decision also reaches `approve`.
    pub fn stage_before_park(&self) -> Option<Stage> {
        if self.stage != Stage::NeedsHuman {
            return None;
        }
        let at = self
            .stage_history
            .iter()
            .rposition(|e| e.stage == Stage::NeedsHuman)?;
        at.checked_sub(1).map(|i| self.stage_history[i].stage)
    }

    fn apply_move(&mut self, to: Stage, reason: Option<&str>, now: f64) {
        if self.stage != to {
            self.stage = to;
            self.stage_since = now;
            self.stage_history.push(StageEntry { stage: to, at: now });
        }
        self.reason = if to == Stage::NeedsHuman {
            reason.map(str::to_string)
        } else {
            None
        };
        if to != Stage::NeedsHuman {
            self.park_kind = None;
            self.park_at = None;
            self.park_summary = None;
            self.park_resume = None;
        }
    }

    /// The base sha is recorded once. Changing it needs `force`.
    pub fn set_base(&mut self, sha: &str, force: bool) -> Result<(), CoreError> {
        match &self.base {
            Some(have) if have != sha && !force => Err(CoreError::BaseChange {
                have: have.clone(),
                want: sha.to_string(),
            }),
            _ => {
                self.base = Some(sha.to_string());
                Ok(())
            }
        }
    }
}

/// The stages a draft card moves through before it becomes a job.
pub const DRAFT_STAGES: [&str; 5] = [
    "interviewing",
    "writing-spec",
    "writing-plans",
    "drafting-from-issue",
    "draft-failed",
];

/// A feature that is still being specified. It has no job yet. New in the draft cards series.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub slug: String,
    pub feature: String,
    /// One of `DRAFT_STAGES`.
    pub stage: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec_file: Option<String>,
    pub created: String,
    pub updated_at: f64,
    /// The issue an intake pass is drafting. Only intake cards have it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<u32>,
    /// The reason code of a failed draft, such as `draft-refused`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The cleaned reason text of a failed draft, for the dashboard and `factory status`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The path of the reason file that holds the full reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_file: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Board {
    #[serde(default)]
    pub jobs: Vec<Job>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drafts: Vec<Draft>,
}

impl Board {
    /// A missing file is an empty board. Any other failure is an error, so a corrupt file is never overwritten by accident.
    pub fn load(path: &Path) -> Result<Board, CoreError> {
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(serde_json::from_str(&text)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Board::default()),
            Err(e) => Err(CoreError::io(path, e)),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), CoreError> {
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        write_atomic(path, text.as_bytes())
    }

    pub fn find(&self, id: &str) -> Result<&Job, CoreError> {
        let id = crate::ids::normalize_id(id)?;
        self.jobs
            .iter()
            .find(|j| j.id == id)
            .ok_or(CoreError::NoJob(id))
    }

    /// Takes a job out of the board and returns it. The job folder is not touched.
    pub fn remove_job(&mut self, id: &str) -> Result<Job, CoreError> {
        let id = crate::ids::normalize_id(id)?;
        let at = self
            .jobs
            .iter()
            .position(|j| j.id == id)
            .ok_or(CoreError::NoJob(id))?;
        Ok(self.jobs.remove(at))
    }

    /// The series id of a job that is one of a series of two or more plans and has another job
    /// of that series on the board. Removing such a job would break the chaining.
    pub fn series_with_siblings(&self, id: &str) -> Option<String> {
        let job = self.jobs.iter().find(|j| j.id == id)?;
        let pos = job.series.as_ref().filter(|p| p.total >= 2)?;
        let sid = pos.id.as_ref()?;
        let shared = self
            .jobs
            .iter()
            .any(|o| o.id != job.id && o.series.as_ref().and_then(|p| p.id.as_ref()) == Some(sid));
        shared.then(|| sid.clone())
    }

    /// The job at a series place: one that is not cancelled, else the first cancelled one.
    pub fn series_member(&self, series_id: &str, index: u32) -> Option<&Job> {
        let mut at_place = self.jobs.iter().filter(|j| {
            j.series
                .as_ref()
                .is_some_and(|s| s.id.as_deref() == Some(series_id) && s.index == index)
        });
        let first = at_place.next()?;
        if !first.cancelled {
            return Some(first);
        }
        Some(at_place.find(|j| !j.cancelled).unwrap_or(first))
    }

    /// The live job that took the series place of job `id`. `None` for a job without a series id,
    /// a missing job, or when no other live job holds the place.
    pub fn replacement_of(&self, id: &str) -> Option<&Job> {
        let job = self.jobs.iter().find(|j| j.id == id)?;
        let pos = job.series.as_ref()?;
        let member = self.series_member(pos.id.as_deref()?, pos.index)?;
        (member.id != id && !member.cancelled).then_some(member)
    }

    pub fn find_mut(&mut self, id: &str) -> Result<&mut Job, CoreError> {
        let id = crate::ids::normalize_id(id)?;
        self.jobs
            .iter_mut()
            .find(|j| j.id == id)
            .ok_or(CoreError::NoJob(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_full_sha_takes_forty_hex_characters() {
        let a = "a".repeat(40);
        assert!(is_full_sha(&a));
        assert!(is_full_sha(&a.to_uppercase()));
        assert!(!is_full_sha(&"a".repeat(39)));
        assert!(!is_full_sha(&"a".repeat(41)));
        assert!(!is_full_sha(&format!("{}g", "a".repeat(39))));
        assert!(!is_full_sha(""));
        assert!(!is_full_sha("--force"));
    }

    fn job_with_head(head: Option<String>) -> Job {
        let mut j = Job::new("012", "d", "s", "2026-10-16", "f", 1.0);
        j.head = head;
        j
    }

    #[test]
    fn moved_refusal_names_both_commits() {
        let j = job_with_head(Some("b".repeat(40)));
        assert_eq!(
            j.moved_refusal(&"a".repeat(40)).as_deref(),
            Some("job 012 moved from aaaaaaa to bbbbbbb since you approved it, look at it again")
        );
    }

    #[test]
    fn a_head_compares_without_case() {
        let j = job_with_head(Some("a".repeat(40)));
        assert_eq!(j.moved_refusal(&"A".repeat(40)), None);
    }

    #[test]
    fn a_head_for_a_job_without_one_is_refused() {
        let j = job_with_head(None);
        assert_eq!(
            j.moved_refusal(&"a".repeat(40)).as_deref(),
            Some("job 012 has no commit, but you approved aaaaaaa, look at it again")
        );
    }

    fn at(id: &str, sid: &str, index: u32, cancelled: bool) -> Job {
        let mut j = in_series(id, sid, 3);
        j.series.as_mut().expect("series").index = index;
        j.cancelled = cancelled;
        j
    }

    #[test]
    fn series_member_prefers_a_live_job_over_a_cancelled_one() {
        let b = Board {
            jobs: vec![
                at("001", "S1", 1, true),
                at("002", "S1", 2, false),
                at("003", "S1", 1, false),
            ],
            ..Default::default()
        };
        assert_eq!(b.series_member("S1", 1).expect("member").id, "003");
        assert_eq!(b.series_member("S1", 2).expect("member").id, "002");
        assert!(b.series_member("S1", 3).is_none());
        assert!(b.series_member("S2", 1).is_none());
    }

    #[test]
    fn series_member_falls_back_to_a_cancelled_job() {
        let b = Board {
            jobs: vec![at("001", "S1", 1, true)],
            ..Default::default()
        };
        assert_eq!(b.series_member("S1", 1).expect("member").id, "001");
    }

    #[test]
    fn replacement_of_names_the_live_job_at_the_same_place() {
        let b = Board {
            jobs: vec![
                at("001", "S1", 1, true),
                at("002", "S1", 2, false),
                at("003", "S1", 1, false),
            ],
            ..Default::default()
        };
        assert_eq!(b.replacement_of("001").expect("replaced").id, "003");
        assert!(
            b.replacement_of("003").is_none(),
            "a live job is not replaced by itself"
        );
        assert!(b.replacement_of("002").is_none());
        assert!(b.replacement_of("009").is_none());
        let plain = Board {
            jobs: vec![Job::new("001", "d", "s", "c", "f", 1.0)],
            ..Default::default()
        };
        assert!(plain.replacement_of("001").is_none());
    }

    fn in_series(id: &str, sid: &str, total: u32) -> Job {
        let mut j = Job::new(id, "d", "s", "2026-10-16", "f", 1.0);
        j.series = Some(SeriesPos {
            plan_file: "p.md".into(),
            index: 1,
            total,
            id: Some(sid.into()),
        });
        j
    }

    #[test]
    fn remove_job_takes_one_job_and_reports_a_missing_one() {
        let mut b = Board {
            jobs: vec![
                Job::new("001", "d", "s", "c", "f", 1.0),
                Job::new("002", "d", "s", "c", "f", 1.0),
            ],
            ..Default::default()
        };
        assert_eq!(b.remove_job("1").expect("removed").id, "001");
        assert_eq!(b.jobs.len(), 1);
        assert!(matches!(b.remove_job("1"), Err(CoreError::NoJob(_))));
    }

    #[test]
    fn series_with_siblings_needs_a_series_of_two_and_another_member() {
        let b = Board {
            jobs: vec![
                in_series("001", "S1", 2),
                in_series("002", "S1", 2),
                in_series("003", "S2", 2),
            ],
            ..Default::default()
        };
        assert_eq!(b.series_with_siblings("001"), Some("S1".to_string()));
        assert_eq!(b.series_with_siblings("003"), None);
        let single = Board {
            jobs: vec![in_series("001", "S1", 1), in_series("002", "S1", 1)],
            ..Default::default()
        };
        assert_eq!(single.series_with_siblings("001"), None);
        let plain = Board {
            jobs: vec![Job::new("001", "d", "s", "c", "f", 1.0)],
            ..Default::default()
        };
        assert_eq!(plain.series_with_siblings("001"), None);
    }

    #[test]
    fn the_estimate_field_is_optional_and_round_trips() {
        let mut job = Job::new("001", "d", "s", "2026-10-16", "f", 1.0);
        let json = serde_json::to_string(&job).expect("json");
        assert!(!json.contains("estimate"), "{json}");
        job.estimate = Some(crate::cost::Estimate {
            group: "small".into(),
            median: 250_000,
            low: 220_000,
            high: 310_000,
            n: 4,
            n_approx: 4,
        });
        let back: Job =
            serde_json::from_str(&serde_json::to_string(&job).expect("json")).expect("load");
        assert_eq!(back.estimate.as_ref().map(|e| e.median), Some(250_000));
    }

    #[test]
    fn series_pos_id_is_optional_and_left_out_when_none() {
        let old: SeriesPos =
            serde_json::from_str(r#"{"plan_file":"p.md","index":1,"total":2}"#).expect("old shape");
        assert_eq!(old.id, None);
        let text = serde_json::to_string(&old).expect("json");
        assert!(!text.contains("\"id\""), "{text}");
        let with = SeriesPos {
            id: Some("S2".into()),
            ..old
        };
        let text = serde_json::to_string(&with).expect("json");
        assert!(text.contains(r#""id":"S2""#), "{text}");
    }

    #[test]
    fn issues_are_optional_and_left_out_when_empty() {
        let mut j = job();
        let text = serde_json::to_string(&j).expect("json");
        assert!(!text.contains("\"issues\""), "{text}");
        let back: Job = serde_json::from_str(&text).expect("old shape");
        assert!(back.issues.is_empty());
        j.issues = vec![20, 21];
        let text = serde_json::to_string(&j).expect("json");
        assert!(text.contains(r#""issues":[20,21]"#), "{text}");
        let back: Job = serde_json::from_str(&text).expect("round trip");
        assert_eq!(back.issues, vec![20, 21]);
    }

    #[test]
    fn park_summary_is_optional_and_round_trips() {
        let mut job = Job::new("001", "d", "s", "2026-10-16", "f", 1.0);
        let json = serde_json::to_string(&job).expect("json");
        assert!(!json.contains("park_summary"), "{json}");
        job.park_summary = Some("verdict changes, round 2".to_string());
        let back: Job =
            serde_json::from_str(&serde_json::to_string(&job).expect("json")).expect("parse");
        assert_eq!(
            back.park_summary.as_deref(),
            Some("verdict changes, round 2")
        );
    }

    #[test]
    fn leaving_needs_human_clears_the_summary() {
        let mut job = Job::new("001", "d", "s", "2026-10-16", "f", 1.0);
        job.set_stage(Stage::Build, None, false, 2.0)
            .expect("build");
        job.park_summary = Some("why".to_string());
        job.set_stage(Stage::NeedsHuman, Some("why"), false, 3.0)
            .expect("park");
        assert_eq!(job.park_summary.as_deref(), Some("why"));
        job.set_stage(Stage::Build, None, true, 4.0).expect("back");
        assert_eq!(job.reason, None);
        assert_eq!(job.park_summary, None);
    }

    #[test]
    fn park_fields_are_set_kept_and_cleared_by_set_stage() {
        let mut job = Job::new("001", "d", "s", "2026-10-16", "f", 1.0);
        job.set_stage(Stage::Build, None, false, 2.0)
            .expect("build");
        job.park_kind = Some("checks-failed".to_string());
        job.park_at = Some(5);
        job.set_stage(Stage::NeedsHuman, Some("why"), false, 3.0)
            .expect("park");
        assert_eq!(job.park_kind.as_deref(), Some("checks-failed"));
        assert_eq!(job.park_at, Some(5));
        job.set_stage(Stage::Build, None, true, 4.0).expect("back");
        assert_eq!(job.park_kind, None);
        assert_eq!(job.park_at, None);
    }

    #[test]
    fn an_old_job_loads_without_park_resume() {
        let mut job = Job::new("001", "d", "s", "2026-10-16", "f", 1.0);
        let json = serde_json::to_string(&job).expect("json");
        assert!(!json.contains("park_resume"), "{json}");
        let back: Job = serde_json::from_str(&json).expect("parse");
        assert_eq!(back.park_resume, None);
        job.park_resume = Some(crate::park::ResumeAt::Merge);
        let json = serde_json::to_string(&job).expect("json");
        assert!(json.contains("\"park_resume\":\"merge\""), "{json}");
    }

    #[test]
    fn leaving_needs_human_clears_park_resume() {
        let mut job = Job::new("001", "d", "s", "2026-10-16", "f", 1.0);
        job.set_stage(Stage::NeedsHuman, Some("why"), false, 2.0)
            .expect("park");
        job.park_resume = Some(crate::park::ResumeAt::Merge);
        job.resume(Stage::Approve, 3.0).expect("resume");
        assert_eq!(job.park_resume, None);
    }

    #[test]
    fn stage_before_park_reads_history() {
        let mut job = Job::new("001", "d", "s", "2026-10-16", "f", 1.0);
        assert_eq!(job.stage_before_park(), None);
        job.set_stage(Stage::Build, None, false, 2.0)
            .expect("build");
        job.set_stage(Stage::Review, None, false, 3.0)
            .expect("review");
        job.set_stage(Stage::Approve, None, false, 4.0)
            .expect("approve");
        assert_eq!(job.stage_before_park(), None);
        job.set_stage(Stage::NeedsHuman, Some("why"), false, 5.0)
            .expect("park");
        assert_eq!(job.stage_before_park(), Some(Stage::Approve));
    }

    #[test]
    fn builder_last_round_trips_and_is_omitted_when_none() {
        let mut j = Job::new("001", "d", "s", "2026-10-20", "f", 1.0);
        assert!(j.builder_last.is_none());
        assert!(!serde_json::to_string(&j)
            .expect("json")
            .contains("builder_last"));
        j.builder_last = Some(BuilderLast {
            task: 1,
            id: "sess-1".into(),
            ended_at: 1_700_000_000,
            end_ctx: 31_000,
        });
        let text = serde_json::to_string(&j).expect("json");
        let back: Job = serde_json::from_str(&text).expect("back");
        assert_eq!(back.builder_last, j.builder_last);
    }

    #[test]
    fn task_session_round_trips() {
        let mut j = Job::new("001", "d", "s", "2026-10-20", "f", 1.0);
        assert!(j.task_session.is_none());
        assert!(!serde_json::to_string(&j)
            .expect("json")
            .contains("task_session"));
        j.task_session = Some(TaskSession {
            task: 2,
            id: "sess-9".to_string(),
            tip: "abc1234".to_string(),
        });
        let value = serde_json::to_value(&j).expect("json");
        assert_eq!(
            value["task_session"],
            serde_json::json!({"task": 2, "id": "sess-9", "tip": "abc1234"})
        );
        let back: Job = serde_json::from_value(value).expect("parse");
        assert_eq!(back.task_session, j.task_session);
    }

    #[test]
    fn batch_snapshot_is_optional_and_omitted_when_unset() {
        let job = Job::new(
            "001",
            "2026-10-17-001-demo",
            "demo",
            "2026-10-17",
            "demo",
            0.0,
        );
        assert!(job.batch_snapshot.is_none());
        let text = serde_json::to_string(&job).expect("json");
        assert!(!text.contains("batch_snapshot"), "{text}");
        let mut with = job.clone();
        with.batch_snapshot = Some("abc1234".to_string());
        let back: Job =
            serde_json::from_str(&serde_json::to_string(&with).expect("json")).expect("parse");
        assert_eq!(back.batch_snapshot.as_deref(), Some("abc1234"));
    }

    #[test]
    fn an_old_board_without_park_fields_loads_and_new_fields_are_skipped_when_empty() {
        let job = Job::new("001", "d", "s", "2026-10-16", "f", 1.0);
        let json = serde_json::to_string(&job).expect("json");
        assert!(
            !json.contains("park_kind") && !json.contains("park_at"),
            "{json}"
        );
        let back: Job = serde_json::from_str(&json).expect("load");
        assert_eq!(back.park_kind, None);
    }

    #[test]
    fn review_missing_is_true_until_the_code_review_has_a_verdict() {
        let mut j = Job::new("001", "d", "s", "2026-10-17", "f", 1.0);
        assert!(j.review_missing(), "a fresh job has a pending review");
        j.set_review("code", ReviewState::Running);
        assert!(j.review_missing());
        j.set_review("code", ReviewState::Pass);
        assert!(!j.review_missing());
        j.set_review("code", ReviewState::Changes);
        assert!(!j.review_missing());
        j.reset_reviews();
        assert!(j.review_missing(), "a fix round resets the verdict");
        j.reviews.clear();
        assert!(j.review_missing(), "an absent review is missing too");
    }

    #[test]
    fn an_unknown_review_state_loads_as_unknown() {
        let state: ReviewState = serde_json::from_str("\"reviewing\"").expect("parse");
        assert_eq!(state, ReviewState::Unknown);
    }

    #[test]
    fn an_unknown_review_state_counts_as_missing() {
        let mut j = Job::new("001", "d", "s", "2026-11-22", "f", 1.0);
        j.set_review("code", ReviewState::Unknown);
        assert!(j.review_missing());
        assert_eq!(j.missing_reviews(), vec!["code"]);
    }

    #[test]
    fn known_review_states_round_trip() {
        for (state, word) in [
            (ReviewState::Pending, "\"pending\""),
            (ReviewState::Running, "\"running\""),
            (ReviewState::Pass, "\"pass\""),
            (ReviewState::Changes, "\"changes\""),
            (ReviewState::Skipped, "\"skipped\""),
            (ReviewState::Failed, "\"failed\""),
            (ReviewState::Unknown, "\"unknown\""),
        ] {
            assert_eq!(serde_json::to_string(&state).expect("write"), word);
            assert_eq!(
                serde_json::from_str::<ReviewState>(word).expect("read"),
                state
            );
        }
    }

    fn fresh_job() -> Job {
        Job::new("001", "d", "s", "2026-10-17", "f", 1.0)
    }

    #[test]
    fn review_missing_needs_every_reviewer_role() {
        let mut j = fresh_job();
        j.set_reviewers(&["code".to_string(), "security".to_string()]);
        j.set_review("code", ReviewState::Pass);
        assert!(j.review_missing());
        assert_eq!(j.missing_reviews(), vec!["security"]);
        j.set_review("security", ReviewState::Skipped);
        assert!(!j.review_missing());
    }

    #[test]
    fn set_reviewers_creates_one_pending_entry_per_role() {
        let mut j = fresh_job();
        j.set_review("security", ReviewState::Pass);
        j.set_review("format", ReviewState::Pass);
        j.set_reviewers(&["code".to_string()]);
        assert_eq!(j.reviews.get("code"), Some(&ReviewState::Pending));
        assert!(!j.reviews.contains_key("security"));
        assert_eq!(j.reviews.get("format"), Some(&ReviewState::Pass));
    }

    #[test]
    fn review_missing_ignores_gate_keys() {
        let mut j = fresh_job();
        j.set_review("code", ReviewState::Pass);
        j.set_review("format", ReviewState::Changes);
        assert!(!j.review_missing());
    }

    #[test]
    fn an_absent_code_review_is_missing() {
        let mut j = fresh_job();
        j.reviews.clear();
        assert!(j.review_missing());
        assert_eq!(j.missing_reviews(), vec!["code"]);
        j.set_review("security", ReviewState::Pass);
        assert!(j.review_missing());
        assert_eq!(j.missing_reviews(), vec!["code"]);
    }

    #[test]
    fn reset_reviews_clears_gate_keys() {
        let mut j = fresh_job();
        j.set_reviewers(&["code".to_string(), "security".to_string()]);
        j.set_review("code", ReviewState::Pass);
        j.set_review("security", ReviewState::Pass);
        j.set_review("format", ReviewState::Pass);
        j.set_review("lint", ReviewState::Changes);
        j.reset_reviews();
        assert_eq!(j.reviews.len(), 2);
        assert_eq!(j.reviews.get("code"), Some(&ReviewState::Pending));
        assert_eq!(j.reviews.get("security"), Some(&ReviewState::Pending));
    }

    #[test]
    fn the_missing_message_names_the_roles() {
        let mut j = fresh_job();
        j.set_reviewers(&["code".to_string(), "security".to_string()]);
        assert!(j
            .review_missing_message()
            .contains("has no code and security review yet"));
        j.set_review("code", ReviewState::Pass);
        let m = j.review_missing_message();
        assert!(m.contains("has no security review yet"), "{m}");
        assert!(m.contains("approve --without-review"), "{m}");
    }

    #[test]
    fn approve_is_refused_until_every_reviewer_has_a_verdict() {
        let mut j = fresh_job();
        j.set_reviewers(&["code".to_string(), "security".to_string()]);
        j.set_stage(Stage::NeedsHuman, Some("parked"), false, 1.0)
            .expect("stage");
        j.set_review("code", ReviewState::Pass);
        let refusal = j.approve_refusal(ApproveFlags::default()).expect("refused");
        assert!(refusal.contains("has no security review yet"), "{refusal}");
        assert_eq!(j.approve_refusal(flags(true, false)), None);
        j.set_review("security", ReviewState::Pass);
        assert_eq!(j.approve_refusal(ApproveFlags::default()), None);
    }

    #[test]
    fn the_review_missing_message_names_the_problem_and_the_options() {
        let j = Job::new("020", "d", "s", "2026-10-17", "f", 1.0);
        let m = j.review_missing_message();
        assert!(m.starts_with("job 020 has no code review yet"), "{m}");
        assert!(
            m.contains("use rework") && m.contains("approve --without-review"),
            "{m}"
        );
    }

    #[test]
    fn rework_hint_is_rework_for_a_checks_failed_park() {
        let mut j = Job::new("001", "d", "s", "2026-10-17", "f", 1.0);
        j.stage = Stage::NeedsHuman;
        j.set_review("code", ReviewState::Pending);
        j.park_kind = Some("checks-failed".into());
        j.park_resume = Some(crate::park::ResumeAt::Rereview);
        let m = j.review_missing_message();
        assert!(m.contains("use rework, or approve"), "{m}");
        assert!(!m.contains("factory retry 001"), "{m}");
    }

    #[test]
    fn escalated_model_is_optional_and_omitted_when_unset() {
        let mut j = Job::new("001", "d", "s", "2026-10-17", "f", 1.0);
        assert!(!serde_json::to_string(&j)
            .expect("json")
            .contains("escalated_model"));
        j.escalated_model = Some("opus".to_string());
        let back: Job =
            serde_json::from_str(&serde_json::to_string(&j).expect("json")).expect("parse");
        assert_eq!(back.escalated_model.as_deref(), Some("opus"));
    }

    #[test]
    fn builder_session_model_is_optional_and_omitted_when_unset() {
        let mut j = Job::new("001", "d", "s", "2026-10-17", "f", 1.0);
        assert!(!serde_json::to_string(&j)
            .expect("json")
            .contains("builder_session_model"));
        j.builder_session_model = Some("opus".to_string());
        let back: Job =
            serde_json::from_str(&serde_json::to_string(&j).expect("json")).expect("parse");
        assert_eq!(back.builder_session_model.as_deref(), Some("opus"));
    }

    #[test]
    fn fix_source_is_optional_and_omitted_when_unset() {
        let mut j = Job::new("001", "d", "s", "2026-10-17", "f", 1.0);
        assert!(!serde_json::to_string(&j)
            .expect("json")
            .contains("fix_source"));
        j.fix_source = Some("checks".to_string());
        let back: Job =
            serde_json::from_str(&serde_json::to_string(&j).expect("json")).expect("parse");
        assert_eq!(back.fix_source.as_deref(), Some("checks"));
    }

    #[test]
    fn job_provider_is_optional_and_old_boards_load() {
        let mut j = job();
        let text = serde_json::to_string(&j).expect("json");
        assert!(!text.contains("provider"), "{text}");
        let back: Job = serde_json::from_str(&text).expect("old job loads");
        assert_eq!(back.provider, None);
        j.provider = Some("codex".into());
        let text = serde_json::to_string(&j).expect("json");
        let back: Job = serde_json::from_str(&text).expect("parse");
        assert_eq!(back.provider.as_deref(), Some("codex"));
    }

    #[test]
    fn job_intake_issue_is_optional_and_absent_from_old_boards() {
        let mut j = job();
        let text = serde_json::to_string(&j).expect("json");
        assert!(!text.contains("intake_issue"), "{text}");
        let back: Job = serde_json::from_str(&text).expect("old job loads");
        assert_eq!(back.intake_issue, None);
        j.intake_issue = Some(42);
        let text = serde_json::to_string(&j).expect("json");
        let back: Job = serde_json::from_str(&text).expect("parse");
        assert_eq!(back.intake_issue, Some(42));
    }

    #[test]
    fn job_intake_card_is_optional_and_absent_from_old_boards() {
        let mut j = job();
        let text = serde_json::to_string(&j).expect("json");
        assert!(!text.contains("intake_card"), "{text}");
        let back: Job = serde_json::from_str(&text).expect("old job loads");
        assert_eq!(back.intake_card, None);
        j.intake_card = Some("d9824bdc84454327be8b5b47500af6ce".into());
        let text = serde_json::to_string(&j).expect("json");
        let back: Job = serde_json::from_str(&text).expect("parse");
        assert_eq!(
            back.intake_card.as_deref(),
            Some("d9824bdc84454327be8b5b47500af6ce")
        );
    }

    #[test]
    fn is_intake_is_true_for_either_marker() {
        let mut j = job();
        assert!(!j.is_intake());
        j.intake_issue = Some(7);
        assert!(j.is_intake());
        j.intake_issue = None;
        j.intake_card = Some("d9824bdc84454327be8b5b47500af6ce".into());
        assert!(j.is_intake());
    }

    #[test]
    fn checks_pass_is_optional_and_round_trips() {
        let mut j = job();
        let text = serde_json::to_string(&j).expect("json");
        assert!(!text.contains("checks_pass"), "{text}");
        let back: Job = serde_json::from_str(&text).expect("parse");
        assert_eq!(back.checks_pass, None);
        j.checks_pass = Some(ChecksPass {
            head: "abc".into(),
            commands: vec!["cargo check".into()],
        });
        let text = serde_json::to_string(&j).expect("json");
        assert!(text.contains("checks_pass"), "{text}");
        let back: Job = serde_json::from_str(&text).expect("parse");
        assert_eq!(back, j);
    }

    #[test]
    fn last_review_and_rework_base_are_optional_and_round_trip() {
        let mut j = job();
        let text = serde_json::to_string(&j).expect("json");
        assert!(!text.contains("last_review"), "{text}");
        assert!(!text.contains("rework_base"), "{text}");
        j.last_review = Some(LastReview {
            round: 2,
            verdict: "changes".into(),
            blockers: 1,
            file: "review-code-r2.md".into(),
            source: "review".into(),
        });
        j.rework_base = 1;
        let text = serde_json::to_string(&j).expect("json");
        let back: Job = serde_json::from_str(&text).expect("parse");
        assert_eq!(back, j);
        assert!(back.changes_open());
        j.last_review.as_mut().expect("set").verdict = "approve".into();
        assert!(!j.changes_open());
    }

    fn with_last_review(verdict: &str) -> Job {
        let mut j = job();
        j.stage = Stage::NeedsHuman;
        j.last_review = Some(LastReview {
            round: 2,
            verdict: verdict.into(),
            blockers: 3,
            file: "review-code-r2.md".into(),
            source: "review".into(),
        });
        j
    }

    fn flags(without_review: bool, waive: bool) -> ApproveFlags {
        ApproveFlags {
            without_review,
            waive,
            ..ApproveFlags::default()
        }
    }

    fn overriding(waive: bool) -> ApproveFlags {
        ApproveFlags {
            waive,
            override_checks: true,
            ..ApproveFlags::default()
        }
    }

    fn parked_on(kind: &str) -> Job {
        let mut j = job();
        j.stage = Stage::NeedsHuman;
        j.park_kind = Some(kind.into());
        j
    }

    fn checks_failed_with_open_changes() -> Job {
        let mut j = with_last_review("changes");
        j.park_kind = Some("checks-failed".into());
        j.set_review("code", ReviewState::Pending);
        j
    }

    #[test]
    fn failed_checks_need_an_override() {
        let want = "job 001 stopped on failed checks: use rework, or approve --override \"<reason>\" to merge anyway";
        let mut j = parked_on("checks-failed");
        for f in [ApproveFlags::default(), flags(true, false)] {
            assert_eq!(j.approve_refusal(f).as_deref(), Some(want));
        }
        assert_eq!(j.approve_refusal(overriding(false)), None);
        j.last_review = Some(LastReview {
            round: 1,
            verdict: "missing".into(),
            blockers: 0,
            file: "review-code-r1.md".into(),
            source: "review".into(),
        });
        j.set_review("code", ReviewState::Changes);
        assert_eq!(j.approve_refusal(overriding(false)), None);
    }

    #[test]
    fn an_override_needs_a_waiver_for_open_blockers() {
        let j = checks_failed_with_open_changes();
        let want = "job 001 stopped on failed checks: use rework, or approve --override \"<reason>\" --waive \"<reason>\" to merge anyway";
        assert_eq!(
            j.approve_refusal(ApproveFlags::default()).as_deref(),
            Some(want)
        );
        let m = j.approve_refusal(overriding(false)).expect("refused");
        assert!(
            m.contains("open review blockers") && m.contains("--waive"),
            "{m}"
        );
        assert_eq!(j.approve_refusal(overriding(true)), None);

        let mut no_changes = parked_on("checks-failed");
        no_changes.set_review("code", ReviewState::Pending);
        assert_eq!(
            no_changes.approve_refusal(overriding(true)).as_deref(),
            Some("job 001 has no open review findings to waive")
        );
    }

    #[test]
    fn failed_setup_and_tampering_are_never_approved() {
        let all = [
            ApproveFlags::default(),
            flags(true, false),
            flags(false, true),
            overriding(false),
        ];
        for (kind, want) in [
            (
                "setup-failed",
                "job 001 stopped on a failed setup and has no work to merge: use factory retry 001, rework, or cancel",
            ),
            (
                "builder-tampered",
                "job 001 stopped because the builder changed a protected file, and that work was not committed: use rework, or cancel",
            ),
        ] {
            let j = parked_on(kind);
            for f in all {
                assert_eq!(j.approve_refusal(f).as_deref(), Some(want), "{kind} {f:?}");
            }
        }
    }

    #[test]
    fn an_override_needs_failed_checks() {
        let want = "job 001 did not stop on failed checks, so there is nothing to override";
        let risky = parked_on("risky-diff");
        assert_eq!(
            risky.approve_refusal(overriding(false)).as_deref(),
            Some(want)
        );
        let mut approve = job();
        approve.stage = Stage::Approve;
        assert_eq!(
            approve.approve_refusal(overriding(false)).as_deref(),
            Some(want)
        );
    }

    #[test]
    fn approve_refusal_blocks_every_flag_while_a_role_has_no_verdict() {
        for state in [
            ReviewState::Failed,
            ReviewState::Pending,
            ReviewState::Running,
        ] {
            for resume in [None, Some(crate::park::ResumeAt::Review)] {
                let mut j = with_last_review("changes");
                j.set_review("code", ReviewState::Changes);
                j.set_review("security", state);
                j.park_resume = resume;
                for (without_review, waive) in [(false, false), (true, false), (false, true)] {
                    let m = j
                        .approve_refusal(flags(without_review, waive))
                        .expect("refused");
                    assert!(
                        m.contains("3 open review blockers from round 2 (review-code-r2.md)"),
                        "{m}"
                    );
                    assert!(m.contains("no security review yet"), "{m}");
                    assert!(
                        !m.contains("--waive") && !m.contains("--without-review"),
                        "{m}"
                    );
                    let hint = if resume.is_some() {
                        "use factory retry 001, or cancel"
                    } else {
                        "use rework, or cancel"
                    };
                    assert!(m.contains(hint), "{m}");
                }
            }
        }
    }

    #[test]
    fn waive_still_works_when_every_role_has_a_verdict() {
        let mut j = with_last_review("changes");
        j.set_review("code", ReviewState::Changes);
        assert!(
            j.approve_refusal(flags(false, true)).is_none(),
            "no security role"
        );
        j.set_review("security", ReviewState::Pass);
        assert!(j.approve_refusal(flags(false, true)).is_none());
        j.set_review("security", ReviewState::Skipped);
        assert!(j.approve_refusal(flags(false, true)).is_none());
    }

    #[test]
    fn approve_refusal_series_message_only_for_series_waiting() {
        let mut j = job();
        j.stage = Stage::NeedsHuman;
        j.park_resume = Some(crate::park::ResumeAt::Build);
        j.park_kind = Some("machine-waiting".into());
        let m = j.approve_refusal(flags(true, false));
        assert!(!m.unwrap_or_default().contains("earlier plan"));
    }

    #[test]
    fn new_job_fields_are_optional() {
        let j = job();
        let mut v = serde_json::to_value(&j).expect("serialize");
        assert!(v.get("machine_wait").is_none());
        assert!(v.get("no_change_round").is_none());
        v.as_object_mut().unwrap().remove("machine_wait");
        let back: Job = serde_json::from_value(v).expect("loads without the fields");
        assert_eq!(back.machine_wait, None);
        assert_eq!(back.no_change_round, None);
    }

    #[test]
    fn approve_refusal_names_retry_on_a_build_resume_park() {
        let mut j = job();
        j.stage = Stage::NeedsHuman;
        j.park_resume = Some(crate::park::ResumeAt::Build);
        j.park_kind = Some("series-waiting".into());
        for without_review in [true, false] {
            let m = j
                .approve_refusal(flags(without_review, false))
                .expect("refused");
            assert!(m.contains("factory retry 001"), "{m}");
            assert!(m.contains("earlier plan"), "{m}");
        }
    }

    #[test]
    fn approve_refusal_names_retry_on_a_review_resume_park() {
        for resume in [
            crate::park::ResumeAt::Review,
            crate::park::ResumeAt::Rereview,
        ] {
            let mut j = with_last_review("changes");
            j.set_review("code", ReviewState::Changes);
            j.park_resume = Some(resume);
            let m = j.approve_refusal(ApproveFlags::default()).expect("refused");
            assert!(m.contains("use factory retry 001, cancel"), "{m}");
            let mut j = with_last_review("missing");
            j.set_review("code", ReviewState::Changes);
            j.park_resume = Some(resume);
            let m = j.approve_refusal(ApproveFlags::default()).expect("refused");
            assert!(m.contains("use factory retry 001, cancel"), "{m}");
            let mut j = job();
            j.stage = Stage::NeedsHuman;
            j.set_review("code", ReviewState::Pending);
            j.park_resume = Some(resume);
            let m = j.approve_refusal(ApproveFlags::default()).expect("refused");
            assert!(m.contains("use factory retry 001, or approve"), "{m}");
        }
    }

    #[test]
    fn approve_refusal_names_forced_rework_on_a_merge_resume_park() {
        for resume in [crate::park::ResumeAt::Merge, crate::park::ResumeAt::Sync] {
            let mut j = with_last_review("changes");
            j.set_review("code", ReviewState::Changes);
            j.park_resume = Some(resume);
            let m = j.approve_refusal(ApproveFlags::default()).expect("refused");
            assert!(
                m.contains("use factory rework 001 --force <note>, cancel"),
                "{m}"
            );
            assert!(!m.contains("factory retry"), "{m}");
            let mut j = job();
            j.stage = Stage::NeedsHuman;
            j.set_review("code", ReviewState::Pending);
            j.park_resume = Some(resume);
            let m = j.approve_refusal(ApproveFlags::default()).expect("refused");
            assert!(
                m.contains("use factory rework 001 --force <note>, or approve"),
                "{m}"
            );
        }
    }

    #[test]
    fn approve_refusal_follows_the_last_review() {
        // No last review: as today, the review-missing rule decides.
        let mut j = job();
        j.stage = Stage::NeedsHuman;
        j.set_review("code", ReviewState::Pending);
        assert!(j.approve_refusal(ApproveFlags::default()).is_some());
        assert!(j.approve_refusal(flags(true, false)).is_none());
        assert!(j
            .approve_refusal(flags(false, true))
            .expect("refused")
            .contains("no open review findings to waive"));
        j.set_review("code", ReviewState::Pass);
        assert!(j.approve_refusal(ApproveFlags::default()).is_none());

        // Approve verdict: plain is allowed, waive is refused.
        let mut j = with_last_review("approve");
        j.set_review("code", ReviewState::Pass);
        assert!(j.approve_refusal(ApproveFlags::default()).is_none());
        assert!(j.approve_refusal(flags(true, false)).is_none());
        assert!(j.approve_refusal(flags(false, true)).is_some());

        // Changes verdict: only waive is allowed.
        let mut j = with_last_review("changes");
        j.set_review("code", ReviewState::Changes);
        let m = j.approve_refusal(ApproveFlags::default()).expect("refused");
        assert!(
            m.contains("3 open review blockers from round 2 (review-code-r2.md)")
                && m.contains("approve --waive"),
            "{m}"
        );
        assert!(j.approve_refusal(flags(true, false)).is_some());
        assert!(j.approve_refusal(flags(false, true)).is_none());

        // Missing verdict: stored as changes on the board, so the review is not pending.
        let mut j = with_last_review("missing");
        j.set_review("code", ReviewState::Changes);
        let m = j.approve_refusal(ApproveFlags::default()).expect("refused");
        assert!(
            m.contains("did not finish")
                && m.contains("rework")
                && m.contains("cancel")
                && m.contains("--without-review"),
            "{m}"
        );
        assert!(j.approve_refusal(flags(true, false)).is_none());
        assert!(j.approve_refusal(flags(false, true)).is_some());
    }

    #[test]
    fn without_review_is_refused_while_changes_are_open() {
        let mut j = with_last_review("changes");
        j.set_review("code", ReviewState::Changes);
        let m = j.approve_refusal(flags(true, false)).expect("refused");
        assert!(m.contains("--waive"), "{m}");
        // With the code review itself unfinished, no flag is offered at all.
        j.set_review("code", ReviewState::Pending);
        let m = j.approve_refusal(flags(true, false)).expect("refused");
        assert!(
            m.contains("no code review yet") && !m.contains("--waive"),
            "{m}"
        );
    }

    #[test]
    fn old_board_without_new_fields_loads() {
        let text = r#"{"id":"001","dir":"d","slug":"s","created":"2026-10-13","feature":"f",
          "branch":"factory/001-s","stage":"needs-human","round":2,"stage_since":1.0,
          "reviews":{"code":"changes"}}"#;
        let back: Job = serde_json::from_str(text).expect("old job loads");
        assert_eq!(back.last_review, None);
        assert_eq!(back.rework_base, 0);
        assert!(!back.changes_open());
    }

    #[test]
    fn last_review_path_stays_in_the_job_folder() {
        let dir = Path::new("/jobs/001");
        let mut last = LastReview {
            round: 2,
            verdict: "changes".into(),
            blockers: 1,
            file: "review-code-r2.md".into(),
            source: "review".into(),
        };
        assert_eq!(last.path_in(dir), Some(dir.join("review-code-r2.md")));
        last.file = "../../etc/passwd".into();
        assert_eq!(last.path_in(dir), Some(dir.join("passwd")));
        last.file = "/abs/review.md".into();
        assert_eq!(last.path_in(dir), Some(dir.join("review.md")));
        last.file = "..".into();
        assert_eq!(last.path_in(dir), None);
        last.file = String::new();
        assert_eq!(last.path_in(dir), None);
    }

    fn job() -> Job {
        Job::new(
            "001",
            "2026-10-13-001-x",
            "x",
            "2026-10-13",
            "feature",
            100.0,
        )
    }

    #[test]
    fn set_stage_updates_since_only_on_change_and_manages_reason() {
        let mut j = job();
        j.set_stage(Stage::Build, None, false, 200.0)
            .expect("spec to build");
        assert_eq!(j.stage_since, 200.0);
        j.set_stage(Stage::Build, None, false, 300.0)
            .expect("same stage");
        assert_eq!(j.stage_since, 200.0);
        j.set_stage(Stage::NeedsHuman, Some("risky diff"), false, 400.0)
            .expect("park");
        assert_eq!(j.reason.as_deref(), Some("risky diff"));
        j.resume(Stage::Review, 500.0).expect("resume");
        assert_eq!(j.reason, None);
    }

    #[test]
    fn a_cancelled_job_refuses_every_move_except_needs_human() {
        for force in [false, true] {
            for to in [
                Stage::Spec,
                Stage::Build,
                Stage::Review,
                Stage::Approve,
                Stage::Merged,
            ] {
                let mut j = job();
                j.set_stage(Stage::NeedsHuman, Some("cancelled: x"), false, 1.0)
                    .expect("park");
                j.cancelled = true;
                let before = j.clone();
                let err = j.set_stage(to, None, force, 2.0).expect_err("refused");
                assert!(
                    matches!(err, CoreError::Cancelled),
                    "{to} force={force}: {err}"
                );
                assert_eq!(j, before, "refused move leaves the job untouched");
            }
        }
    }

    #[test]
    fn a_cancelled_job_can_still_park_again() {
        let mut j = job();
        j.set_stage(Stage::Build, None, false, 1.0).expect("build");
        j.cancelled = true;
        j.set_stage(Stage::NeedsHuman, Some("again"), false, 2.0)
            .expect("park again");
        assert_eq!(j.reason.as_deref(), Some("again"));
        assert!(j.cancelled);
    }

    #[test]
    fn resume_moves_needs_human_to_build_review_or_approve() {
        for to in [Stage::Build, Stage::Review, Stage::Approve] {
            let mut j = job();
            j.set_stage(Stage::NeedsHuman, Some("risky"), false, 1.0)
                .expect("park");
            j.park_kind = Some("risky".into());
            j.park_at = Some(1);
            j.park_summary = Some("sum".into());
            let n = j.stage_history.len();
            j.resume(to, 3.0).expect("resume");
            assert_eq!(j.stage, to);
            assert_eq!(j.reason, None);
            assert_eq!(j.park_kind, None);
            assert_eq!(j.park_at, None);
            assert_eq!(j.park_summary, None);
            assert_eq!(j.stage_since, 3.0);
            assert_eq!(j.stage_history.len(), n + 1);
        }
    }

    #[test]
    fn resume_refuses_spec_merged_and_other_stages() {
        for to in [Stage::Spec, Stage::Merged] {
            let mut j = job();
            j.set_stage(Stage::NeedsHuman, Some("x"), false, 1.0)
                .expect("park");
            let before = j.clone();
            let err = j.resume(to, 2.0).expect_err("refused");
            assert!(matches!(err, CoreError::StageMove { .. }), "{to}: {err}");
            assert_eq!(j, before);
        }
        let mut j = job();
        j.set_stage(Stage::Review, None, false, 1.0)
            .expect("review");
        let before = j.clone();
        let err = j.resume(Stage::Build, 2.0).expect_err("refused");
        assert!(matches!(err, CoreError::StageMove { .. }), "{err}");
        assert_eq!(j, before);
    }

    #[test]
    fn resume_refuses_a_cancelled_job() {
        let mut j = job();
        j.set_stage(Stage::NeedsHuman, Some("x"), false, 1.0)
            .expect("park");
        j.cancelled = true;
        let err = j.resume(Stage::Build, 2.0).expect_err("refused");
        assert!(matches!(err, CoreError::Cancelled), "{err}");
    }

    #[test]
    fn refused_move_leaves_the_job_untouched() {
        let mut j = job();
        j.set_stage(Stage::Merged, None, false, 200.0)
            .expect("forward");
        let before = j.clone();
        assert!(j.set_stage(Stage::Build, None, false, 300.0).is_err());
        assert_eq!(j, before);
    }

    #[test]
    fn set_stage_appends_history_in_order() {
        let mut j = job();
        assert_eq!(
            j.stage_history,
            vec![StageEntry {
                stage: Stage::Spec,
                at: 100.0
            }]
        );
        j.set_stage(Stage::Build, None, false, 200.0)
            .expect("build");
        j.set_stage(Stage::Build, None, false, 250.0)
            .expect("same stage");
        j.set_stage(Stage::Review, None, false, 300.0)
            .expect("review");
        let seen: Vec<(Stage, f64)> = j.stage_history.iter().map(|e| (e.stage, e.at)).collect();
        assert_eq!(
            seen,
            vec![
                (Stage::Spec, 100.0),
                (Stage::Build, 200.0),
                (Stage::Review, 300.0)
            ]
        );
    }

    #[test]
    fn refused_move_appends_no_history() {
        let mut j = job();
        j.set_stage(Stage::Merged, None, false, 200.0)
            .expect("forward");
        let n = j.stage_history.len();
        assert!(j.set_stage(Stage::Build, None, false, 300.0).is_err());
        assert_eq!(j.stage_history.len(), n);
    }

    #[test]
    fn history_and_budget_are_written_as_the_server_reads_them(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut j = job();
        j.budget_weighted = Some(3_000_000);
        let v = serde_json::to_value(&j)?;
        assert_eq!(v["stage_history"][0]["stage"], "spec");
        assert_eq!(v["stage_history"][0]["at"], 100.0);
        assert_eq!(v["budget_weighted"], 3_000_000);
        j.stage_history.clear();
        j.budget_weighted = None;
        let v = serde_json::to_value(&j)?;
        assert!(v.get("stage_history").is_none() && v.get("budget_weighted").is_none());
        Ok(())
    }

    #[test]
    fn base_is_set_once() {
        let mut j = job();
        j.set_base("aaa", false).expect("first");
        j.set_base("aaa", false).expect("same value is fine");
        assert!(j.set_base("bbb", false).is_err());
        j.set_base("bbb", true).expect("forced");
        assert_eq!(j.base.as_deref(), Some("bbb"));
    }
}
