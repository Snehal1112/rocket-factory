//! The multi-job driver that bridges to plan 04's single-job `Engine`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use factory_agent::{AgentRunner, EventSink};
use factory_core::{Config, CoreError, Job, Layout, Ledger};
use factory_git::{GitError, Repo};

use crate::{
    BoardStore, Engine, EngineError, ReviewOutcome, StageOutcome, StoreError, DEFAULT_LOCK_WAIT,
};

impl From<CoreError> for EngineError {
    fn from(e: CoreError) -> Self {
        match e {
            CoreError::Cancelled => EngineError::Cancelled,
            other => EngineError::Core(other.to_string()),
        }
    }
}
impl From<GitError> for EngineError {
    fn from(e: GitError) -> Self {
        EngineError::Git(e.to_string())
    }
}
impl From<std::io::Error> for EngineError {
    fn from(e: std::io::Error) -> Self {
        EngineError::Io(e.to_string())
    }
}
impl From<StoreError> for EngineError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::Core(CoreError::Cancelled) => EngineError::Cancelled,
            other => EngineError::Msg(other.to_string()),
        }
    }
}

impl From<crate::LeaseError> for EngineError {
    fn from(e: crate::LeaseError) -> Self {
        EngineError::Msg(e.to_string())
    }
}

impl From<crate::ProjectLeaseError> for EngineError {
    fn from(e: crate::ProjectLeaseError) -> Self {
        match e {
            crate::ProjectLeaseError::Held { .. } => EngineError::ProjectBusy(e.to_string()),
            other => EngineError::Msg(other.to_string()),
        }
    }
}

impl From<crate::SeriesError> for EngineError {
    fn from(e: crate::SeriesError) -> Self {
        EngineError::Msg(e.to_string())
    }
}

/// Builds the runner of one job. It is called with the job id every time a job starts a stage,
/// so a runner (and its event sink) never carries another job's id.
pub type RunnerFactory = Box<dyn Fn(&str) -> Arc<dyn AgentRunner>>;

/// Owns the repo, config and board store, and builds a plan 04 `Engine` per job.
pub struct Driver {
    layout: Layout,
    repo: Repo,
    config: Config,
    store: BoardStore,
    runner_for: RunnerFactory,
    lease_owner: Option<String>,
    lock_wait: Duration,
    /// How long a merge waits for the repository merge lock.
    merge_lock_wait: Duration,
    agent_files: Vec<factory_core::AgentFile>,
    /// The user-wide folders Codex lists skills from.
    codex_skill_roots: Vec<PathBuf>,
    /// The disk check, sleep and clock every engine's machine wait uses.
    machine: crate::MachineWait,
    /// How many `ProjectGuard`s are alive. While one is, `run_job` keeps the project lease.
    project_holds: AtomicU32,
    /// How long a lease lasts without a renewal.
    lease_ttl: f64,
    /// How often the heartbeat renews the leases.
    heartbeat: Duration,
    /// The jobs the heartbeat renews. The heartbeat thread gets a clone of this, never the driver.
    shared: Arc<Mutex<Held>>,
    /// Set by the heartbeat when the run lost a lease.
    lost: Arc<LostFlag>,
    /// The running heartbeat, one for all nested guards.
    beat: Mutex<Option<Heartbeat>>,
    tracker: Box<dyn crate::Tracker>,
    /// The spec review `factory new` used last, or the reason the last run did not finish.
    pub(crate) last_review: Mutex<Option<ReviewRecord>>,
}

/// One spec review kept in memory, so a call that validates twice reviews once.
#[derive(Clone)]
pub(crate) struct ReviewRecord {
    pub(crate) key: String,
    pub(crate) file: PathBuf,
    pub(crate) text: String,
    pub(crate) saved: bool,
    /// Why the run did not finish. Such a record has no text and no file on disk.
    pub(crate) failure: Option<String>,
}

/// Why a run lost its lease.
#[derive(Clone, Debug, PartialEq)]
pub enum LostReason {
    /// Another owner holds a lease.
    TakenOver,
    /// The project lease file is unreadable, with the message of the error.
    Corrupt(String),
}

/// Set by the heartbeat when the run lost its lease. The run loop, the agent runs and the merge read it.
#[derive(Default)]
pub struct LostFlag {
    reason: Mutex<Option<LostReason>>,
}

impl LostFlag {
    pub fn new() -> LostFlag {
        LostFlag::default()
    }

    pub fn set(&self, reason: LostReason) {
        *self.reason.lock().unwrap_or_else(|e| e.into_inner()) = Some(reason);
    }

    pub fn reset(&self) {
        *self.reason.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn is_set(&self) -> bool {
        self.reason
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// The error that stops a run. An unset flag gives the taken-over text.
    pub fn error(&self) -> EngineError {
        let reason = self.reason.lock().unwrap_or_else(|e| e.into_inner());
        match &*reason {
            Some(LostReason::Corrupt(text)) => EngineError::Msg(text.clone()),
            _ => EngineError::Msg("project is busy: another owner holds the project lease (the lease was taken over), this run stops".into()),
        }
    }
}

/// What the heartbeat renews right now.
#[derive(Default)]
struct Held {
    /// The job named in the project lease.
    project_job: String,
    /// The job whose board lease is renewed. None while no job runs.
    job_lease: Option<String>,
}

/// The thread that renews the leases while a guard is alive.
struct Heartbeat {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<()>,
}

impl Heartbeat {
    /// Stops the thread and waits for it. It wakes at once, so this returns quickly.
    fn finish(self) {
        self.stop.store(true, Ordering::SeqCst);
        self.handle.thread().unpark();
        // A panic in the thread is not an error of the run.
        let _ = self.handle.join();
    }
}

/// The config of a probe run. The flag overrides the project's agent CLI for this run only. A
/// harness other than the project's gets its own default models, because the project's model ids
/// belong to the other CLI.
fn probe_config(config: &Config, harness: factory_core::Harness) -> Config {
    let mut config = config.clone();
    let other = harness.as_str() != config.agent_cli();
    config.agent_cli = Some(harness.as_str().to_string());
    if !other {
        return config;
    }
    match harness {
        factory_core::Harness::Codex => {
            let model = factory_core::project::CODEX_DEFAULT_MODEL.to_string();
            config.builder_model = model.clone();
            config.reviewer_model = model.clone();
            config.kb_model = model;
            config.reviewer_model_large = None;
            config.escalation_model = None;
        }
        factory_core::Harness::Claude => {
            let defaults = Config::default();
            config.builder_model = defaults.builder_model;
            config.reviewer_model = defaults.reviewer_model;
            config.kb_model = defaults.kb_model;
            config.reviewer_model_large = defaults.reviewer_model_large;
            config.escalation_model = defaults.escalation_model;
        }
    }
    config
}

fn lock_held(m: &Mutex<Held>) -> MutexGuard<'_, Held> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Holds the project lease until it is dropped. A driver with no lease owner gets a guard that does nothing.
#[must_use = "the project lease is released when the guard is dropped"]
pub struct ProjectGuard<'a> {
    driver: Option<&'a Driver>,
}

impl ProjectGuard<'_> {
    /// True when the heartbeat found another owner holding a lease. The run must stop.
    pub fn lost(&self) -> bool {
        self.driver.is_some_and(|d| d.lease_lost())
    }
}

impl Drop for ProjectGuard<'_> {
    fn drop(&mut self) {
        if let Some(driver) = self.driver {
            if driver.project_holds.fetch_sub(1, Ordering::SeqCst) == 1 {
                // The thread ends first, so it cannot write the lease again after the release.
                let beat = driver.beat.lock().unwrap_or_else(|e| e.into_inner()).take();
                if let Some(beat) = beat {
                    beat.finish();
                }
                driver.release_project();
            }
        }
    }
}

/// Holds the job lease of one job. Dropping it drops that lease and leaves the project lease alone.
#[must_use = "the job lease is released when the guard is dropped"]
pub struct JobGuard<'a> {
    held: Option<(&'a Driver, String)>,
}

impl std::fmt::Debug for JobGuard<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobGuard")
            .field("job", &self.held.as_ref().map(|(_, id)| id))
            .finish()
    }
}

impl Drop for JobGuard<'_> {
    fn drop(&mut self) {
        if let Some((driver, id)) = &self.held {
            if let Some(owner) = &driver.lease_owner {
                // A failed release is not fatal, because the lease expires by itself.
                let _ = crate::release_lease(&driver.store, id, owner, crate::now_secs());
            }
        }
    }
}

/// How long a lease lasts without a renewal.
pub const LEASE_TTL_SECS: f64 = 1800.0;

/// How often the heartbeat renews the leases by default.
pub const HEARTBEAT_SECS: u64 = 60;

/// The heartbeat loop. It uses only cloned values and its own board store.
struct BeatCtx {
    state_dir: PathBuf,
    board_file: PathBuf,
    owner: String,
    ttl: f64,
    wait: Duration,
    heartbeat: Duration,
    shared: Arc<Mutex<Held>>,
    lost: Arc<LostFlag>,
    stop: Arc<AtomicBool>,
}

impl BeatCtx {
    fn run(self) {
        let store = BoardStore::new(&self.board_file, self.wait);
        loop {
            let deadline = Instant::now() + self.heartbeat;
            while !self.stop.load(Ordering::SeqCst) {
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                std::thread::park_timeout(deadline - now);
            }
            if self.stop.load(Ordering::SeqCst) {
                return;
            }
            // The lock keeps a release of the job lease from racing with a renewal.
            let held = lock_held(&self.shared);
            let at = crate::now_secs();
            let project = crate::acquire_project_lease(
                &self.state_dir,
                &held.project_job,
                &self.owner,
                self.ttl,
                at,
                self.wait,
            );
            match &project {
                Err(crate::ProjectLeaseError::Held { .. }) => {
                    self.lost.set(LostReason::TakenOver);
                    return;
                }
                Err(err @ crate::ProjectLeaseError::Corrupt { .. }) => {
                    self.lost.set(LostReason::Corrupt(err.to_string()));
                    return;
                }
                _ => {}
            }
            if let Some(job) = &held.job_lease {
                let lease = crate::acquire_lease(&store, job, &self.owner, self.ttl, at);
                if matches!(lease, Err(crate::LeaseError::Held { .. })) {
                    self.lost.set(LostReason::TakenOver);
                    return;
                }
            }
            // Any other error is a busy lock or a full disk. The next beat tries again.
        }
    }
}

impl Driver {
    pub fn new(
        layout: Layout,
        config: Config,
        runner_for: RunnerFactory,
    ) -> Result<Driver, EngineError> {
        let mut repo = Repo::open(&layout.repo)?
            .with_base_branch(&config.base_branch)
            .with_worktrees_dir(layout.worktrees_dir.clone());
        if let Some(scope) = &layout.scope {
            repo = repo.with_scope(&scope.project, &scope.subpath);
        }
        let store = BoardStore::new(&layout.board_file(), DEFAULT_LOCK_WAIT);
        let tracker: Box<dyn crate::Tracker> = Box::new(crate::GhTracker::new(&layout.repo));
        Ok(Driver {
            layout,
            repo,
            config,
            store,
            runner_for,
            lease_owner: None,
            lock_wait: DEFAULT_LOCK_WAIT,
            merge_lock_wait: crate::MERGE_LOCK_WAIT,
            agent_files: Vec::new(),
            codex_skill_roots: Vec::new(),
            machine: crate::MachineWait::default(),
            project_holds: AtomicU32::new(0),
            lease_ttl: LEASE_TTL_SECS,
            heartbeat: Duration::from_secs(HEARTBEAT_SECS),
            shared: Arc::new(Mutex::new(Held::default())),
            lost: Arc::new(LostFlag::new()),
            beat: Mutex::new(None),
            tracker,
            last_review: Mutex::new(None),
        })
    }

    /// The spec review the last `factory new` call used, for its note. `None` when none ran or the run failed.
    pub fn last_spec_review(&self) -> Option<crate::SpecReviewInfo> {
        crate::spec_check::last_review_info(self)
    }

    /// Replaces the issue tracker. Tests pass a fake.
    pub fn with_tracker(mut self, tracker: Box<dyn crate::Tracker>) -> Driver {
        self.tracker = tracker;
        self
    }

    /// The tracker with no guard. Only intake may call it, a source test pins that. Every other step
    /// goes through `tracker_for`.
    pub fn raw_tracker(&self) -> &dyn crate::Tracker {
        self.tracker.as_ref()
    }

    /// The tracker a post-merge step of `job` may use. An intake job gets one that refuses every write.
    pub fn tracker_for(&self, job: &Job) -> Box<dyn crate::Tracker + '_> {
        if job.is_intake() {
            Box::new(crate::tracker::GuardedTracker::new(self.raw_tracker()))
        } else {
            Box::new(self.raw_tracker())
        }
    }

    /// Changes how long board writes wait for the lock.
    pub fn with_lock_wait(mut self, wait: Duration) -> Driver {
        self.store = BoardStore::new(&self.layout.board_file(), wait);
        self.lock_wait = wait;
        self
    }

    /// Changes how long a merge waits for the repository merge lock.
    pub fn set_merge_lock_wait(&mut self, wait: Duration) {
        self.merge_lock_wait = wait;
    }

    pub(crate) fn merge_lock_wait(&self) -> Duration {
        self.merge_lock_wait
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Sets the agent files every engine of this driver writes into new job worktrees.
    pub fn with_agent_files(mut self, files: Vec<factory_core::AgentFile>) -> Driver {
        self.agent_files = files;
        self
    }

    /// Sets the user-wide skill folders every engine of this driver passes to Codex runs.
    pub fn with_codex_skill_roots(mut self, roots: Vec<PathBuf>) -> Driver {
        self.codex_skill_roots = roots;
        self
    }

    /// Replaces the disk check, sleep and clock of every engine's machine wait. Meant for tests.
    pub fn with_machine_wait(mut self, machine: crate::MachineWait) -> Driver {
        self.machine = machine;
        self
    }

    /// Makes `run_job` take and renew a lease for `owner` on every job it drives.
    pub fn with_lease_owner(mut self, owner: &str) -> Driver {
        self.lease_owner = Some(owner.to_string());
        self
    }

    /// Sets how long a lease lasts and how often the heartbeat renews it. Meant for tests.
    pub fn with_lease_timing(mut self, ttl: f64, heartbeat: Duration) -> Driver {
        self.lease_ttl = ttl;
        self.heartbeat = heartbeat;
        self
    }

    /// True when the heartbeat found another owner holding a lease.
    pub fn lease_lost(&self) -> bool {
        self.lost.is_set()
    }

    /// The error that stops a run whose lease was lost.
    pub fn lost_error(&self) -> EngineError {
        self.lost.error()
    }

    /// Takes or renews the project lease and the job lease when this driver has an owner.
    /// A live lease of another owner is an error. The project lease comes first, so a busy project
    /// leaves the job lease untouched.
    pub fn renew_lease(&self, id: &str) -> Result<(), EngineError> {
        if let Some(owner) = &self.lease_owner {
            let mut held = lock_held(&self.shared);
            self.take_project(id, owner)?;
            held.project_job = id.to_string();
            crate::acquire_lease(&self.store, id, owner, self.lease_ttl, crate::now_secs())?;
            held.job_lease = Some(id.to_string());
        }
        Ok(())
    }

    fn take_project(&self, id: &str, owner: &str) -> Result<crate::LeaseTake, EngineError> {
        let take = crate::acquire_project_lease(
            &self.layout.state_dir,
            id,
            owner,
            self.lease_ttl,
            crate::now_secs(),
            self.lock_wait,
        )?;
        match &take {
            crate::LeaseTake::Fresh => self.reap_children(id, None),
            crate::LeaseTake::TookOverStale { owner: taken, .. } => {
                self.reap_children(id, Some(taken.as_str()).filter(|o| *o != "unknown"));
            }
            crate::LeaseTake::Renewed => {}
        }
        Ok(take)
    }

    /// Kills the registered children that dead owners left behind and reports each outcome. A failure
    /// here never changes the lease take: the lines go to the ledger of job `id`, the log and stderr.
    fn reap_children(&self, id: &str, taken: Option<&str>) {
        let running =
            |pid| crate::procinfo::process_state(pid) == crate::procinfo::ProcState::Running;
        let is_dead =
            |o: &str| Some(o) == taken || crate::owner_state(o) == crate::OwnerState::Dead;
        let lines = factory_procgroup::reap_leftovers(
            &self.layout.state_dir,
            &is_dead,
            &running,
            crate::procinfo::process_start_ms,
        );
        if lines.is_empty() {
            return;
        }
        let ledger = self.job(id).ok().map(|job| self.ledger(&job));
        for line in lines {
            tracing::warn!(event = "children.reap", msg = %line);
            eprintln!("factory: {line}");
            if let Some(Err(e)) = ledger.as_ref().map(|l| l.ruling(&line)) {
                tracing::warn!(event = "children.reap", msg = %format!("ledger note error: {e}"));
            }
        }
    }

    fn release_project(&self) {
        if let Some(owner) = &self.lease_owner {
            // A failed release is not fatal, because the lease expires by itself.
            let _ = crate::release_project_lease(&self.layout.state_dir, owner, self.lock_wait);
        }
    }

    /// Takes the project lease for `job` and keeps it until the guard is dropped. Without a lease owner
    /// it takes nothing and returns a guard that does nothing.
    pub fn hold_project(&self, job: &str) -> Result<ProjectGuard<'_>, EngineError> {
        let Some(owner) = &self.lease_owner else {
            return Ok(ProjectGuard { driver: None });
        };
        // The mutex covers the take and the job name, so the heartbeat never rewrites the lease with an old job.
        let mut held = lock_held(&self.shared);
        self.take_project(job, owner)?;
        held.project_job = job.to_string();
        drop(held);
        if self.project_holds.fetch_add(1, Ordering::SeqCst) == 0 {
            self.lost.reset();
            if let Err(e) = self.start_heartbeat(owner) {
                // No guard exists yet, so the hold is undone here.
                self.project_holds.fetch_sub(1, Ordering::SeqCst);
                self.release_project();
                return Err(e);
            }
        }
        Ok(ProjectGuard { driver: Some(self) })
    }

    /// Takes the job lease for `id` and keeps it until the guard is dropped. It takes no project lease.
    /// Without a lease owner it takes nothing and returns a guard that does nothing.
    pub fn hold_job(&self, id: &str) -> Result<JobGuard<'_>, EngineError> {
        let Some(owner) = &self.lease_owner else {
            return Ok(JobGuard { held: None });
        };
        crate::acquire_lease(&self.store, id, owner, self.lease_ttl, crate::now_secs())?;
        Ok(JobGuard {
            held: Some((self, id.to_string())),
        })
    }

    fn start_heartbeat(&self, owner: &str) -> Result<(), EngineError> {
        let stop = Arc::new(AtomicBool::new(false));
        let ctx = BeatCtx {
            state_dir: self.layout.state_dir.clone(),
            board_file: self.layout.board_file(),
            owner: owner.to_string(),
            ttl: self.lease_ttl,
            wait: self.lock_wait,
            heartbeat: self.heartbeat,
            shared: self.shared.clone(),
            lost: self.lost.clone(),
            stop: stop.clone(),
        };
        // Without the thread the lease would expire during a long step, so a failed start is an error.
        let handle = std::thread::Builder::new()
            .name("lease-heartbeat".into())
            .spawn(move || ctx.run())
            .map_err(|e| EngineError::Msg(format!("cannot start the lease heartbeat: {e}")))?;
        *self.beat.lock().unwrap_or_else(|e| e.into_inner()) = Some(Heartbeat { stop, handle });
        Ok(())
    }

    /// Drops this driver's lease. A failed release is not fatal, because a lease expires by itself.
    /// The project lease stays while a `ProjectGuard` is alive.
    pub fn release_lease(&self, id: &str) {
        if let Some(owner) = &self.lease_owner {
            let mut held = lock_held(&self.shared);
            held.job_lease = None;
            let _ = crate::release_lease(&self.store, id, owner, crate::now_secs());
            drop(held);
            if self.project_holds.load(Ordering::SeqCst) == 0 {
                self.release_project();
            }
        }
    }

    pub fn root(&self) -> &Path {
        &self.layout.repo
    }
    /// The agent files the driver writes into checkouts.
    pub(crate) fn agent_files(&self) -> &[factory_core::AgentFile] {
        &self.agent_files
    }
    /// Runs one agent that belongs to no job yet, through the runner made for `id`.
    pub(crate) fn run_agent_for(
        &self,
        id: &str,
        spec: &factory_agent::AgentSpec,
    ) -> factory_agent::AgentRun {
        (self.runner_for)(id).run(spec)
    }
    pub fn config(&self) -> &Config {
        &self.config
    }
    pub fn repo(&self) -> &Repo {
        &self.repo
    }
    pub fn store(&self) -> &BoardStore {
        &self.store
    }
    /// The path of `events.jsonl`, next to the board.
    pub fn events_path(&self) -> PathBuf {
        self.layout.events_file()
    }

    pub fn job(&self, id: &str) -> Result<Job, EngineError> {
        let board = self.store.load()?;
        Ok(board.find(id)?.clone())
    }
    pub fn job_dir(&self, job: &Job) -> PathBuf {
        self.layout.job_dir(&job.dir)
    }
    pub fn ledger(&self, job: &Job) -> Ledger {
        Ledger::new(self.job_dir(job).join("progress.md"))
    }

    /// Runs the live marker probe with `runner` and saves the report under the probes folder.
    /// The probe has no job, so its engine works in a scratch folder next to the reports.
    pub fn probe(
        &self,
        runner: &dyn AgentRunner,
        harness: factory_core::Harness,
        roles: &[factory_core::ProbeRole],
        delivery: crate::Delivery,
        cli_version: &str,
        stamp: &str,
    ) -> Result<factory_core::ProbeReport, EngineError> {
        let probes_dir = self.layout.probes_dir();
        let scratch = probes_dir.join("work");
        let events = EventSink::null("probe");
        let config = probe_config(&self.config, harness);
        let engine = Engine::new(
            self.store.board_path().to_path_buf(),
            scratch.clone(),
            "probe".to_string(),
            scratch.join("plan.md"),
            &self.repo,
            runner,
            config,
            &events,
        )?
        .with_agent_files(self.agent_files.clone())
        .with_codex_skill_roots(self.codex_skill_roots.clone())
        .with_machine_wait(self.machine.clone());
        crate::run_probe(
            &engine,
            harness,
            roles,
            delivery,
            cli_version,
            &probes_dir,
            stamp,
        )
    }

    /// Builds the runner and event sink for this job and runs `f` on a per-job engine.
    pub(crate) fn with_engine<R>(
        &self,
        id: &str,
        f: impl FnOnce(&Engine) -> Result<R, EngineError>,
    ) -> Result<R, EngineError> {
        let job = self.job(id)?;
        let runner = (self.runner_for)(&job.id);
        let events = EventSink::new(self.events_path(), &job.id);
        let job_dir = self.job_dir(&job);
        let engine = Engine::new(
            self.store.board_path().to_path_buf(),
            job_dir.clone(),
            job.id.clone(),
            job_dir.join("plan.md"),
            &self.repo,
            runner.as_ref(),
            self.config.clone(),
            &events,
        )?
        .with_lock_wait(self.lock_wait)
        .with_lost(self.lost.clone())
        .with_agent_files(self.agent_files.clone())
        .with_codex_skill_roots(self.codex_skill_roots.clone())
        .with_machine_wait(self.machine.clone());
        f(&engine)
    }

    /// Builds the message of the merge (`Merge`) or the sync (`Sync`) commit of a job.
    /// The merge message comes from the plan and the commit notes, the sync message is the fixed text.
    /// Neither runs an agent.
    pub fn commit_message(
        &self,
        id: &str,
        kind: crate::MessageKind,
    ) -> Result<String, EngineError> {
        let job = self.job(id)?;
        let base = job.base.clone().unwrap_or_default();
        let tip = match kind {
            crate::MessageKind::Merge => job.head.clone().unwrap_or_default(),
            crate::MessageKind::Sync => self.repo.tip(self.repo.base_branch())?,
        };
        let req = crate::MessageRequest {
            kind,
            job_id: &job.id,
            slug: &job.slug,
            title: &job.feature,
            base: &base,
            tip: &tip,
            issues: &job.issues,
            closes_ticket: job.series.as_ref().is_none_or(|pos| pos.index >= pos.total),
        };
        match kind {
            crate::MessageKind::Merge => self.with_engine(id, |e| e.job_message(&req)),
            crate::MessageKind::Sync => Ok(factory_core::append_footers(
                &crate::fixed_message(
                    crate::MessageKind::Sync,
                    &job.id,
                    &job.slug,
                    self.repo.base_branch(),
                ),
                &crate::driver_footers(&req),
            )),
        }
    }

    /// Refreshes the KB and writes the outcome to the job ledger. Returns a one-line summary.
    /// A manual run ignores the stop marker and clears it only when the run refreshed or was up to date.
    pub fn kb_refresh(&self, id: &str, manual: bool) -> Result<String, EngineError> {
        // A bad path continues, so the step reports its cause.
        if matches!(self.config.kb_dir_checked(), Ok(None)) {
            return Ok("kb_path is not set".to_string());
        }
        let job = self.job(id)?;
        let ledger = self.ledger(&job);
        let marker = self.layout.kb_stop_file();
        let say = |text: String| -> Result<String, EngineError> {
            // The ledger takes one line, so the text is folded into a single line.
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            ledger.ruling(&text)?;
            Ok(text)
        };
        if !manual && marker.exists() {
            return say(format!(
                "kb refresh skipped, stopped by an earlier change to the main checkout (see {})",
                marker.display()
            ));
        }
        let outcome = match self.with_engine(id, |e| e.kb_refresh_step(Some((&job.id, &job.slug))))
        {
            Ok(o) => o,
            Err(e) => crate::KbOutcome::Failed(e.to_string()),
        };
        if manual
            && matches!(
                outcome,
                crate::KbOutcome::Refreshed { .. } | crate::KbOutcome::UpToDate
            )
        {
            // A missing marker is fine, so the result is ignored.
            let _ = std::fs::remove_file(&marker);
        }
        match outcome {
            crate::KbOutcome::Refreshed { pages } => {
                say(format!("kb refreshed, pages: {}", pages.join(", ")))
            }
            crate::KbOutcome::UpToDate => say("kb up to date".to_string()),
            crate::KbOutcome::Failed(r) => say(format!("kb refresh failed, {r}")),
            crate::KbOutcome::Tampered(r) => {
                let written = marker
                    .parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| std::fs::write(&marker, format!("{r}\n")));
                let mut text =
                    format!("kb refresh changed the main checkout, further refreshes stopped: {r}");
                if let Err(e) = written {
                    text.push_str(&format!(" (marker not written: {e})"));
                }
                say(text)
            }
        }
    }

    pub fn build(&self, id: &str) -> Result<StageOutcome, EngineError> {
        self.with_engine(id, |e| e.build_stage())
    }
    pub fn checks(&self, id: &str) -> Result<StageOutcome, EngineError> {
        self.with_engine(id, |e| e.checks_stage())
    }
    pub fn review(&self, id: &str) -> Result<ReviewOutcome, EngineError> {
        self.with_engine(id, |e| e.review_stage())
    }
    pub fn review_sync(&self, id: &str) -> Result<ReviewOutcome, EngineError> {
        self.with_engine(id, |e| e.review_stage_as(crate::ReviewRun::Sync))
    }
    pub fn review_rebase(&self, id: &str) -> Result<ReviewOutcome, EngineError> {
        self.with_engine(id, |e| e.review_stage_as(crate::ReviewRun::Rebase))
    }
    pub fn apply(&self, id: &str, outcome: &ReviewOutcome) -> Result<StageOutcome, EngineError> {
        self.with_engine(id, |e| e.apply_decision(outcome))
    }
    /// Carries a user's approval over a sync, runs the final checks and moves the job to approve.
    pub(crate) fn carry_approval(
        &self,
        id: &str,
        files: usize,
    ) -> Result<StageOutcome, EngineError> {
        self.with_engine(id, |e| e.carry_approval(files))
    }
    /// Parks a job whose sync review found a risky diff. It runs the final checks and writes the full card.
    pub fn park_after_sync(&self, id: &str, reason: &str) -> Result<StageOutcome, EngineError> {
        self.with_engine(id, |e| e.park_after_sync(reason))
    }
}
