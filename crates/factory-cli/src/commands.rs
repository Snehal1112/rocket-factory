use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use factory_agent::{AgentRunner, ApiKeySource, Caps, ClaudeRunner, CodexRunner, EventSink};
use factory_core::gate_record::{ApprovedBy, GateResult};
use factory_core::{
    ignored_keys_in, outcome_lines, resolve, AgentFile, Config, CostsFile, Home, Layout,
    ParkRecord, Stage,
};
use factory_engine::notion::NotionClient;
use factory_engine::{
    costs_path, create_job_with_spec_accepting, create_one_job_accepting, create_replacement,
    find_draft, force_release_project_lease, gather_costs, lease_is_live, merge_stage, now_secs,
    project_lease_status, remove_draft, run_job, run_series, set_draft_stage, start_draft, today,
    Driver, MergeResult, Replacement, RepoTip, RunEnd, SpecMode, DEFAULT_LOCK_WAIT,
};

use crate::cli::{Cli, Command, SpecCmd};
use crate::costs::{estimate_lines, render_costs, render_trend};
use crate::status::{render_parked, render_project_line, render_status};

#[derive(Debug, thiserror::Error)]
pub enum CliError {
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    Engine(#[from] factory_engine::EngineError),
    #[error("{0}")]
    Store(#[from] factory_engine::StoreError),
    #[error("{0}")]
    Lease(#[from] factory_engine::LeaseError),
    #[error("{0}")]
    Git(#[from] factory_git::GitError),
    #[error("{0}")]
    Core(#[from] factory_core::CoreError),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    /// A probe report with a missing channel, carrying the rendered text. The binary prints it to stdout.
    #[error("{0}")]
    ProbeFailed(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

/// What a command needs: the folder layout, an optional injected runner (tests), the lease owner name
/// and how long board writes wait for the lock.
#[derive(Clone)]
pub struct CliCtx {
    pub layout: Layout,
    pub runner: Option<Arc<dyn AgentRunner>>,
    pub owner: String,
    pub lock_wait: Duration,
    /// The resolved settings of a project. `None` means the settings come from the layout's config file.
    pub config: Option<Config>,
    /// The agent files of a project, written into each job worktree.
    pub agents: Vec<AgentFile>,
    /// Why a project may not start agents. Read-only commands still work.
    pub blocked: Option<String>,
    /// Things the resolver left out without failing, printed by the binary at start-up.
    pub notes: Vec<String>,
    /// An injected issue tracker. `None` means the real `gh` one. Tests use it.
    pub tracker: Option<Arc<dyn factory_engine::Tracker>>,
    /// An injected Notion client. `None` means one is made from the token file. Tests use it.
    pub notion: Option<Arc<NotionClient>>,
    /// The factory home of a registered project. `None` for a repository-local context.
    pub home: Option<Home>,
    /// The registered project name, used to match queued requests. `None` for a repository-local context.
    pub project_name: Option<String>,
}

impl CliCtx {
    /// A context with an injected runner and the default layout inside `root`, used by tests.
    pub fn new(root: PathBuf, runner: Arc<dyn AgentRunner>, owner: &str) -> CliCtx {
        CliCtx::with_layout(Layout::in_repo(&root), runner, owner)
    }

    /// A context with an injected runner and an explicit layout.
    pub fn with_layout(layout: Layout, runner: Arc<dyn AgentRunner>, owner: &str) -> CliCtx {
        CliCtx {
            layout,
            runner: Some(runner),
            owner: owner.to_string(),
            lock_wait: DEFAULT_LOCK_WAIT,
            config: None,
            agents: Vec::new(),
            blocked: None,
            notes: Vec::new(),
            tracker: None,
            notion: None,
            home: None,
            project_name: None,
        }
    }

    /// A context whose driver uses this tracker instead of `gh`. Tests use it.
    pub fn with_tracker(mut self, tracker: Arc<dyn factory_engine::Tracker>) -> CliCtx {
        self.tracker = Some(tracker);
        self
    }

    /// A context whose intake uses this Notion client. Tests use it.
    pub fn with_notion(mut self, client: Arc<NotionClient>) -> CliCtx {
        self.notion = Some(client);
        self
    }

    /// The main checkout.
    pub fn root(&self) -> &std::path::Path {
        &self.layout.repo
    }

    /// A context for the real binary. The root is the main checkout of the current directory.
    /// `FACTORY_LOCK_WAIT` (seconds) is read here, once.
    pub fn from_env(root: Option<PathBuf>) -> Result<CliCtx, CliError> {
        let root = match root {
            Some(r) => r,
            None => {
                let cwd = std::env::current_dir()?;
                factory_git::Repo::open(&cwd)?.root().to_path_buf()
            }
        };
        Ok(CliCtx {
            layout: Layout::in_repo(&root),
            runner: None,
            owner: env_owner(),
            lock_wait: env_lock_wait(),
            config: None,
            agents: Vec::new(),
            blocked: None,
            notes: Vec::new(),
            tracker: None,
            notion: None,
            home: None,
            project_name: None,
        })
    }

    /// A context for a registered project. The settings come from `resolve`, never from the layout's
    /// config file (for a project that file is `project.toml`), which this function never reads.
    pub fn for_project(
        home: &Home,
        name: &str,
        runner: Option<Arc<dyn AgentRunner>>,
        owner: &str,
        lock_wait: Duration,
    ) -> Result<CliCtx, CliError> {
        let file = factory_core::project::get(home, name)?;
        if !file.repo.is_dir() {
            return Err(CliError::Refused(format!(
                "repo path is missing: {}",
                file.repo.display()
            )));
        }
        if !file.folder().is_dir() {
            return Err(CliError::Refused(format!(
                "project folder is missing: {}",
                file.folder().display()
            )));
        }
        let strict = crate::project::base_of_strict(&file);
        let base = strict
            .clone()
            .unwrap_or_else(|| crate::project::base_of(&file));
        let repo = crate::project::open_repo(&file.repo, &base).map_err(CliError::Refused)?;
        let resolved = resolve(home, name, &RepoTip(&repo))?;
        let mut blocked = None;
        if resolved.config.degraded {
            let first = resolved
                .problems
                .first()
                .cloned()
                .unwrap_or_else(|| "the settings failed closed".to_string());
            blocked = Some(match resolved.problems.len() {
                0 | 1 => first,
                n => format!("{first} (and {} more)", n - 1),
            });
        } else if let Err(e) = factory_checks::validate_config(&resolved.config) {
            blocked = Some(format!(
                "a check command would be rejected when a job starts: {e}"
            ));
        }
        if blocked.is_none() && strict.is_none() {
            blocked = Some(format!(
                "project {name} has no valid base_branch setting in project.toml"
            ));
        }
        let ctx = CliCtx {
            layout: resolved.layout,
            runner,
            owner: owner.to_string(),
            lock_wait,
            config: Some(resolved.config),
            agents: resolved.agents,
            blocked,
            notes: resolved.notes,
            tracker: None,
            notion: None,
            home: Some(home.clone()),
            project_name: Some(name.to_string()),
        };
        Ok(ctx)
    }

    /// The file log level: the resolved project level, else the layout config file, else `info`.
    pub fn log_level(&self) -> String {
        match &self.config {
            Some(c) => c.log_level_or_default().to_string(),
            None => std::fs::read_to_string(&self.layout.config_file)
                .ok()
                .and_then(|text| Config::parse(&text).ok())
                .map(|c| c.log_level_or_default().to_string())
                .unwrap_or_else(|| "info".to_string()),
        }
    }

    /// Where the CLI writes its log.
    pub fn log_target(&self, project: Option<&str>) -> factory_telemetry::LogTarget {
        factory_telemetry::LogTarget {
            path: self.layout.log_file(),
            project: project.map(str::to_string),
            scope: factory_telemetry::Scope::Cli,
        }
    }

    /// Refuses commands that start agents or merge when the project is blocked.
    pub fn runnable(&self) -> Result<(), CliError> {
        match &self.blocked {
            Some(reason) => Err(CliError::Refused(format!("project is blocked: {reason}"))),
            None => Ok(()),
        }
    }

    /// The runner of one job. A real runner gets an event sink stamped with that job's id,
    /// so a series never writes the first job's id into later jobs' events.
    pub fn runner_for(&self, job_id: &str) -> Arc<dyn AgentRunner> {
        match &self.runner {
            Some(r) => r.clone(),
            None => {
                let sink = EventSink::new(self.layout.events_file(), job_id);
                // Without a resolved config the same file the driver loads decides.
                let loaded;
                let cfg = match &self.config {
                    Some(c) => Some(c),
                    None => {
                        loaded = Config::load(&self.layout.config_file);
                        Some(&loaded)
                    }
                };
                match runner_kind(cfg) {
                    AgentCli::Codex => Arc::new(CodexRunner::new("codex", sink)),
                    AgentCli::Claude => Arc::new(
                        ClaudeRunner::new("claude", Caps::default(), sink)
                            .with_api_key_source(api_key_source(cfg)),
                    ),
                }
            }
        }
    }

    pub(crate) fn driver(&self) -> Result<Driver, CliError> {
        let config = match &self.config {
            Some(c) => c.clone(),
            None => Config::load(&self.layout.config_file),
        };
        let me = self.clone();
        let driver = Driver::new(
            self.layout.clone(),
            config,
            Box::new(move |id| me.runner_for(id)),
        )?;
        let driver = driver
            .with_lock_wait(self.lock_wait)
            .with_lease_owner(&self.owner);
        let user_home = std::env::var_os("HOME");
        let codex_home = std::env::var_os("CODEX_HOME");
        let driver = driver.with_codex_skill_roots(factory_core::codex_user_skill_roots_from_env(
            user_home.as_deref(),
            codex_home.as_deref(),
        ));
        let driver = if self.agents.is_empty() {
            driver
        } else {
            driver.with_agent_files(self.agents.clone())
        };
        Ok(match &self.tracker {
            Some(t) => driver.with_tracker(Box::new(t.clone())),
            None => driver,
        })
    }
}

/// Which agent CLI a project runs through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentCli {
    Claude,
    Codex,
}

/// The agent CLI of a config. No config or an unset `agent_cli` means Claude.
pub fn runner_kind(cfg: Option<&Config>) -> AgentCli {
    match cfg {
        Some(c) if c.agent_cli() == "codex" => AgentCli::Codex,
        _ => AgentCli::Claude,
    }
}

/// Where the Claude agents of a config get their API credentials. No config means the default.
pub fn api_key_source(cfg: Option<&Config>) -> ApiKeySource {
    let Some(cfg) = cfg else {
        return ApiKeySource::Default;
    };
    if let Some(raw) = cfg.api_key_file.as_deref() {
        // A path that cannot be expanded stays as written, so the run fails instead of falling back.
        return ApiKeySource::File(cfg.api_key_path().unwrap_or_else(|| PathBuf::from(raw)));
    }
    match cfg.allow_api_key {
        Some(true) => ApiKeySource::Env,
        Some(false) => ApiKeySource::Deny,
        None => ApiKeySource::Default,
    }
}

/// A lease owner name that is unique per process start.
pub fn env_owner() -> String {
    format!("driver-{}-{}", std::process::id(), now_secs() as u64)
}

/// Registers the agent and check children of this process in the state folder and kills them when
/// the process gets SIGTERM, SIGINT or SIGHUP. The binary calls it once for every command.
pub fn guard_children(ctx: &CliCtx) {
    factory_procgroup::set_registry(
        ctx.layout.state_dir.clone(),
        ctx.owner.clone(),
        factory_engine::procinfo::process_start_ms,
    );
    factory_procgroup::install_shutdown_handler();
}

/// `FACTORY_LOCK_WAIT` (seconds), or the default.
pub fn env_lock_wait() -> Duration {
    std::env::var("FACTORY_LOCK_WAIT")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_LOCK_WAIT)
}

pub fn validate_rework_note(note: &str) -> Result<(), CliError> {
    validate_one_line(note, "rework note")
}

/// Checks a free-text reason: not empty, one line, at most 200 characters.
pub fn validate_one_line(text: &str, what: &str) -> Result<(), CliError> {
    if text.trim().is_empty() {
        return Err(CliError::Refused(format!("the {what} is empty")));
    }
    if text.contains('\n') || text.contains('\r') {
        return Err(CliError::Refused(format!("the {what} must be one line")));
    }
    if text.chars().count() > 200 {
        return Err(CliError::Refused(format!(
            "the {what} is longer than 200 characters"
        )));
    }
    Ok(())
}

/// Stops when the home was last used by a newer factory than this binary.
pub fn check_home(home: &factory_core::Home) -> Result<(), CliError> {
    factory_core::version::check(home, factory_core::version::FACTORY_VERSION)?;
    Ok(())
}

/// Opens the factory home from the environment and checks its version marker.
pub fn open_home() -> Result<factory_core::Home, CliError> {
    let home = factory_core::Home::from_env()?;
    check_home(&home)?;
    Ok(home)
}

/// Runs one command and returns the text to print.
pub fn dispatch(cli: Cli, ctx: &CliCtx) -> Result<String, CliError> {
    match cli.command {
        Command::New {
            slug,
            feature,
            plans,
            spec,
            model,
            one_job,
            accept_over_budget,
            accept_spec,
            replaces,
        } => new_job(
            ctx,
            &slug,
            &feature,
            NewArgs {
                plans,
                spec,
                model,
                one_job,
                accept_over_budget,
                accept_spec,
                replaces,
            },
        ),
        Command::Run { id, series } => run(ctx, &norm(&id)?, series),
        Command::Status => {
            let d = ctx.driver()?;
            let board = d.store().load()?;
            let lease = project_lease_status(&d.layout().state_dir, now_secs());
            let mut out = render_project_line(&lease);
            out.push_str(&render_status(&board, d.config()));
            out.push_str(&render_parked(&board, |j| ParkRecord::read(&d.job_dir(j))));
            Ok(out)
        }
        Command::Show { id } => {
            let d = ctx.driver()?;
            Ok(serde_json::to_string_pretty(&d.job(&norm(&id)?)?)?)
        }
        Command::Approve {
            id,
            without_review,
            waive,
            override_reason,
            head,
        } => approve(
            ctx,
            &norm(&id)?,
            without_review,
            waive.as_deref(),
            override_reason.as_deref(),
            head.as_deref(),
        ),
        Command::Retry { id } => retry(ctx, &norm(&id)?),
        Command::Rework { id, note, force } => rework(ctx, &norm(&id)?, &note, force),
        Command::Cancel {
            id,
            reason,
            force,
            only,
        } => match factory_core::normalize_id(&id) {
            Ok(id) => cancel(ctx, &id, &reason, force, only),
            Err(_) => cancel_draft(ctx, &id),
        },
        Command::Spec { cmd } => spec(ctx, cmd),
        Command::Cleanup {
            id,
            discard_commits,
        } => cleanup(ctx, &norm(&id)?, discard_commits),
        Command::Tokens { id: Some(id), .. } => tokens(ctx, &norm(&id)?),
        Command::Tokens { days, .. } => cache_tokens(ctx, days),
        Command::Costs { trend } => costs(ctx, trend),
        Command::Probe {
            harness,
            role,
            json,
            delivery,
        } => crate::probe::run_probe_command(ctx, harness, &role, json, delivery),
        Command::Intake { check: true, .. } => crate::intake::run_intake_check(ctx),
        Command::Intake { dry_run, .. } => crate::intake::run_intake_command(ctx, dry_run),
        Command::Project { .. } => Err(CliError::Refused(
            "project commands do not need a repository, run them through project::run".into(),
        )),
        Command::Presets { .. } => Err(CliError::Refused(
            "presets commands do not need a repository, run them through presets::run".into(),
        )),
        Command::Install { .. } => Err(CliError::Refused(
            "install needs no repository, run it through install::run".into(),
        )),
        Command::Plugin { .. } => Err(CliError::Refused(
            "plugin needs no project, run it through plugin::run".into(),
        )),
        Command::Upgrade { .. } => Err(CliError::Refused(
            "upgrade needs no repository, run it through upgrade::run".into(),
        )),
        Command::Log {
            job,
            level,
            event,
            tail,
        } => crate::log::run_log(
            ctx,
            job.as_deref(),
            level.as_deref(),
            event.as_deref(),
            tail,
        ),
        Command::Sync { id } => sync(ctx, &norm(&id)?),
        Command::Tickets { id, dry_run } => tickets(ctx, &norm(&id)?, dry_run),
        Command::KbRefresh { job } => kb_refresh(ctx, &norm(&job)?),
    }
}

fn norm(id: &str) -> Result<String, CliError> {
    Ok(factory_core::normalize_id(id)?)
}

/// The plan related arguments of `factory new`.
struct NewArgs {
    plans: Option<PathBuf>,
    spec: Option<PathBuf>,
    model: Option<String>,
    one_job: bool,
    accept_over_budget: bool,
    accept_spec: Option<String>,
    replaces: Option<String>,
}

fn new_job(ctx: &CliCtx, slug: &str, feature: &str, args: NewArgs) -> Result<String, CliError> {
    let NewArgs {
        plans,
        spec,
        model,
        one_job,
        accept_over_budget,
        accept_spec,
        replaces,
    } = args;
    if let Some(reason) = &accept_spec {
        validate_one_line(reason, "accept-spec reason")?;
    }
    let d = ctx.driver()?;
    if let Some(problem) = model
        .as_deref()
        .and_then(|m| crate::project::job_model_problem(m, d.config().agent_cli()))
    {
        return Err(CliError::Refused(problem));
    }
    let target = replaces.as_deref().map(norm).transpose()?;
    let (job, notes) = match (one_job, plans.as_deref(), target.as_deref()) {
        (false, Some(plan), Some(old)) => {
            let made = create_replacement(
                &d,
                &Replacement {
                    target: old,
                    slug,
                    feature,
                    plan,
                    spec: spec.as_deref(),
                    model: model.as_deref(),
                    accept_spec: accept_spec.as_deref(),
                },
            )?;
            (made, Vec::new())
        }
        (true, Some(plan), _) => {
            let made = create_one_job_accepting(
                &d,
                slug,
                feature,
                plan,
                spec.as_deref(),
                model.as_deref(),
                accept_over_budget,
                accept_spec.as_deref(),
            )?;
            (made.job, made.notes)
        }
        _ => (
            create_job_with_spec_accepting(
                &d,
                slug,
                feature,
                plans.as_deref(),
                spec.as_deref(),
                model.as_deref(),
                SpecMode::Accept(accept_spec.as_deref()),
            )?,
            Vec::new(),
        ),
    };
    let board = d.store().load()?;
    let mut out = format!(
        "created job {} in {}{}",
        job.id,
        job.dir,
        estimate_lines(&board, &job)
    );
    // The created line stays first because factoryd parses it. Notes and warnings follow, one per line.
    for note in &notes {
        out.push_str(&format!("\nnote: {note}"));
    }
    if let Some(review) = d.last_spec_review() {
        let place = if review.saved {
            format!("saved at {}", review.file.display())
        } else {
            format!("not saved ({})", review.file.display())
        };
        out.push_str(&format!("\nnote: spec review {}, {place}", review.verdict));
    }
    for warning in job.spec_warning.iter().flat_map(|w| w.split("; ")) {
        out.push_str(&format!("\nwarning: {warning}"));
    }
    if let Some(old) = &target {
        out.push_str(&format!("\njob {old} replaced by job {}", job.id));
    }
    if plans.is_none() {
        let dir = d.job_dir(&job);
        out.push_str(&format!(
            "\nno plan yet: put plan.md at {}/plan.md before running it",
            dir.display()
        ));
    }
    Ok(out)
}

/// The three lines `spec start` and `spec resume` print.
fn draft_lines(d: &Driver, draft: &factory_core::Draft) -> String {
    let file = draft.spec_file.clone().unwrap_or_else(|| {
        let full = d.layout().draft_spec_file(&draft.created, &draft.slug);
        full.strip_prefix(&d.layout().repo)
            .unwrap_or(&full)
            .to_string_lossy()
            .into_owned()
    });
    let state = if d.layout().repo.join(&file).is_file() {
        "exists"
    } else {
        "missing"
    };
    format!(
        "draft {}\nstage {}\nfile {file} ({state})",
        draft.slug, draft.stage
    )
}

/// The `spec` commands only touch draft cards, so they never start agents and skip `runnable`.
fn spec(ctx: &CliCtx, cmd: SpecCmd) -> Result<String, CliError> {
    let d = ctx.driver()?;
    let draft = match cmd {
        SpecCmd::Start { slug, feature } => start_draft(&d, &slug, &feature, &today(), now_secs())?,
        SpecCmd::Stage { slug, stage } => {
            set_draft_stage(&d, &slug, &stage, now_secs())?;
            return Ok(format!(
                "draft {} moved to {stage}",
                factory_core::slugify(&slug)
            ));
        }
        SpecCmd::Resume { slug } => find_draft(&d, &slug)?.ok_or_else(|| {
            CliError::Refused(format!("no draft named {}", factory_core::slugify(&slug)))
        })?,
    };
    Ok(draft_lines(&d, &draft))
}

/// Removes a draft card. The spec file stays.
fn cancel_draft(ctx: &CliCtx, name: &str) -> Result<String, CliError> {
    let d = ctx.driver()?;
    if find_draft(&d, name)?.is_none() {
        return Err(CliError::Refused(format!("no job or draft named {name}")));
    }
    let draft = remove_draft(&d, name)?;
    Ok(format!(
        "draft {} cancelled, its spec file was kept",
        draft.slug
    ))
}

fn costs(ctx: &CliCtx, trend: bool) -> Result<String, CliError> {
    let d = ctx.driver()?;
    let jobs = gather_costs(&d)?;
    let file = CostsFile::build(&jobs, d.config(), now_secs());
    let mut out = if trend {
        render_trend(file.trend.as_ref())
    } else {
        render_costs(&jobs, &file.groups)
    };
    if let Err(e) = file.write(&costs_path(d.layout())) {
        out.push_str(&format!("\nwarning: could not write costs.json: {e}\n"));
    }
    Ok(out)
}

/// One warning line per ignored commit key that the config file sets. A missing file gives none.
pub fn ignored_key_warnings(config_file: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(config_file) else {
        return Vec::new();
    };
    ignored_keys_in(&text)
        .into_iter()
        .map(|key| format!("warning: {key} has no effect, the driver writes commit messages"))
        .collect()
}

fn run(ctx: &CliCtx, id: &str, series: bool) -> Result<String, CliError> {
    for line in ignored_key_warnings(&ctx.layout.config_file) {
        eprintln!("{line}");
    }
    ctx.runnable()?;
    let d = ctx.driver()?;
    // The project lease comes first, so a second driver is refused before any stage work.
    // The guard lives until the command returns, a series included.
    let _project = d.hold_project(id)?;
    // The driver takes the job lease and its heartbeat renews it until the guard below releases it.
    d.renew_lease(id)?;
    // The job lease is released on every exit path, an error from the run included.
    let _guard = LeaseGuard {
        driver: &d,
        id: id.to_string(),
    };
    let end = if series {
        run_series(&d, id)?
    } else {
        run_job(&d, id)?
    };
    Ok(match end {
        RunEnd::Merged => outcome_lines::merged_line(None),
        RunEnd::NeedsHuman(reason) => outcome_lines::needs_human_line(&reason),
    })
}

fn retry(ctx: &CliCtx, id: &str) -> Result<String, CliError> {
    ctx.runnable()?;
    let _span = factory_engine::job_span(id).entered();
    let d = ctx.driver()?;
    // The project lease and the job lease are held until the command returns, as `run` does.
    let _project = d.hold_project(id)?;
    d.renew_lease(id)?;
    let _guard = LeaseGuard {
        driver: &d,
        id: id.to_string(),
    };
    let end = match factory_engine::retry_job(&d, id) {
        Err(factory_engine::EngineError::Refused(text)) => return Err(CliError::Refused(text)),
        other => other?,
    };
    Ok(match end {
        RunEnd::Merged => outcome_lines::merged_line(None),
        RunEnd::NeedsHuman(reason) => outcome_lines::needs_human_line(&reason),
    })
}

fn sync(ctx: &CliCtx, id: &str) -> Result<String, CliError> {
    ctx.runnable()?;
    let _span = factory_engine::job_span(id).entered();
    let d = ctx.driver()?;
    // The project lease and the job lease are held until the command returns, as `run` does.
    let _project = d.hold_project(id)?;
    d.renew_lease(id)?;
    let _guard = LeaseGuard {
        driver: &d,
        id: id.to_string(),
    };
    let base = d.repo().base_branch().to_string();
    let outcome = match factory_engine::sync_requested(&d, id) {
        Err(factory_engine::EngineError::Refused(text)) => return Err(CliError::Refused(text)),
        other => other?,
    };
    Ok(match outcome {
        factory_engine::SyncOutcome::UpToDate => format!("job {id} is up to date with {base}"),
        factory_engine::SyncOutcome::Synced => format!("job {id} synced with {base}"),
        factory_engine::SyncOutcome::Parked(reason, _) => outcome_lines::needs_human_line(&reason),
    })
}

/// Releases the lease on every exit path. A crashed driver's lease is free once its process is gone, or when it expires.
struct LeaseGuard<'a> {
    driver: &'a Driver,
    id: String,
}

impl Drop for LeaseGuard<'_> {
    fn drop(&mut self) {
        self.driver.release_lease(&self.id);
    }
}

/// Refuses when the job in the store no longer has the commit `seen`, if the caller named one.
fn refuse_if_moved(
    store: &factory_engine::BoardStore,
    id: &str,
    seen: Option<&str>,
) -> Result<(), CliError> {
    let Some(seen) = seen else {
        return Ok(());
    };
    let board = store.load()?;
    let job = board.find(id)?;
    // The first check saw a head, so a job that lost it since has moved too.
    if job.head.is_none() {
        return Err(CliError::Refused(format!(
            "job {id} lost its head since you approved it, look at it again"
        )));
    }
    match job.moved_refusal(seen) {
        Some(refusal) => Err(CliError::Refused(refusal)),
        None => Ok(()),
    }
}

/// Takes the leases with `take`, then checks the head again, because the job can move while the
/// approve waits. The leases are dropped when the check refuses.
fn take_leases_then_recheck<T>(
    take: impl FnOnce() -> Result<T, CliError>,
    store: &factory_engine::BoardStore,
    id: &str,
    seen: Option<&str>,
) -> Result<T, CliError> {
    let held = take()?;
    refuse_if_moved(store, id, seen)?;
    Ok(held)
}

fn approve(
    ctx: &CliCtx,
    id: &str,
    without_review: bool,
    waive: Option<&str>,
    override_reason: Option<&str>,
    head: Option<&str>,
) -> Result<String, CliError> {
    if head.is_some_and(|h| !factory_core::is_full_sha(h)) {
        return Err(CliError::Refused(
            "head must be 40 hexadecimal characters".to_string(),
        ));
    }
    if let Some(reason) = waive {
        validate_one_line(reason, "waive reason")?;
    }
    if let Some(reason) = override_reason {
        validate_one_line(reason, "override reason")?;
    }
    ctx.runnable()?;
    let _span = factory_engine::job_span(id).entered();
    let d = ctx.driver()?;
    let job = d.job(id)?;
    if job.cancelled {
        return Err(CliError::Refused(format!("job {id} was cancelled")));
    }
    if job.stage != Stage::NeedsHuman && job.stage != Stage::Approve {
        return Err(CliError::Refused(format!(
            "job {id} is in stage {}, approve needs needs-human or approve",
            job.stage
        )));
    }
    if job.batch_snapshot.is_some() {
        return Err(CliError::Refused(format!(
            "job {id} has a pending batch commit, use rework to finish it"
        )));
    }
    // The owner approved one commit, so a job that moved is refused before anything else.
    if let Some(refusal) = head.and_then(|seen| job.moved_refusal(seen)) {
        return Err(CliError::Refused(refusal));
    }
    // A job with files outside the project folder stays parked until the builder removes them.
    // This is the real blocker, so it comes before the review check.
    if let Some(head) = job.head.as_deref() {
        if let Some(reason) = factory_engine::scope_violation(d.repo(), head)? {
            return Err(CliError::Refused(format!(
                "job {id} cannot be approved, {reason}; use rework so the builder removes them"
            )));
        }
    }
    // A parked job whose review never ran must not merge unseen, unless the user says so.
    if let Some(refusal) = job.approve_refusal(factory_core::ApproveFlags {
        without_review,
        waive: waive.is_some(),
        override_checks: override_reason.is_some(),
    }) {
        return Err(CliError::Refused(refusal));
    }
    // The project lease is held through the merge and released on every exit path. The driver takes
    // the job lease and its heartbeat renews it until the guard releases it.
    let (_project, _guard) = take_leases_then_recheck(
        || {
            let project = d.hold_project(id)?;
            d.renew_lease(id)?;
            let guard = LeaseGuard {
                driver: &d,
                id: id.to_string(),
            };
            Ok((project, guard))
        },
        d.store(),
        id,
        head,
    )?;
    let now = now_secs();
    // The waiver is written first, so a failed write leaves the job where it was.
    let waived = if let Some(reason) = waive {
        let review = job.last_review.as_ref();
        let file = review.map_or("", |r| r.file.as_str());
        let text = review
            .and_then(|r| r.path_in(&d.job_dir(&job)))
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default();
        let blockers = factory_engine::waived_blockers(&text);
        let count = blockers.len();
        factory_engine::record_waiver(
            &d.job_dir(&job),
            factory_engine::Waiver {
                head: job.head.clone().unwrap_or_default(),
                round: review.map_or(0, |r| r.round),
                file: file.to_string(),
                reason: reason.to_string(),
                at: now.max(0.0) as u64,
                tickets: vec![None; count],
                blockers,
                superseded: false,
            },
        )?;
        Some((reason, count))
    } else {
        None
    };
    d.store().update_job(id, |j| {
        if j.stage == Stage::NeedsHuman {
            factory_engine::resume_logged(j, Stage::Approve, now)
        } else {
            factory_engine::set_stage_logged(j, Stage::Approve, None, false, now)
        }
    })?;
    let without_a_review = without_review && job.stage == Stage::NeedsHuman && job.review_missing();
    let gate = match (override_reason, waived) {
        (Some(why), Some((_, count))) => (
            GateResult::Waived,
            format!("approved by the user, checks failed, waived {count} blockers: {why}"),
        ),
        (Some(why), None) => (
            GateResult::Waived,
            format!("approved by the user, checks failed: {why}"),
        ),
        (None, Some((reason, count))) => {
            (GateResult::Waived, format!("{reason}, {count} blockers"))
        }
        (None, None) if without_a_review => {
            (GateResult::Note, "approved without a review".to_string())
        }
        (None, None) => (GateResult::Pass, "approved by the user".to_string()),
    };
    let ruling = if let Some(why) = override_reason {
        tracing::info!(
            event = "operator.approve",
            without_review,
            overridden = true,
            override_reason = %factory_telemetry::cap_message(why),
            waived = waived.is_some(),
            msg = "approved by the user"
        );
        match waived {
            Some((_, count)) => {
                format!("approved by the user, checks failed, waived {count} blockers: {why}")
            }
            None => format!("approved by the user, checks failed: {why}"),
        }
    } else if let Some((reason, count)) = waived {
        tracing::info!(
            event = "operator.approve",
            without_review,
            waived = true,
            waive_reason = %factory_telemetry::cap_message(reason),
            msg = "approved by the user"
        );
        format!("approved by the user, waived {count} blockers: {reason}")
    } else {
        tracing::info!(
            event = "operator.approve",
            without_review,
            msg = "approved by the user"
        );
        if without_a_review {
            "approved by the user without a review".to_string()
        } else {
            "approved by the user".to_string()
        }
    };
    d.ledger(&job).ruling(&ruling)?;
    factory_engine::record_approve(&d, &job, gate.0, &gate.1, ApprovedBy::User);
    Ok(match merge_stage(&d, id)? {
        MergeResult::Merged(sha) => outcome_lines::merged_line(Some(&sha)),
        MergeResult::Parked(reason) => outcome_lines::parked_line(&reason),
    })
}

fn rework(ctx: &CliCtx, id: &str, note: &str, force: bool) -> Result<String, CliError> {
    validate_rework_note(note)?;
    let _span = factory_engine::job_span(id).entered();
    let d = ctx.driver()?;
    let job = d.job(id)?;
    if let Some(new) = d.store().load()?.replacement_of(id) {
        return Err(CliError::Refused(format!(
            "job {id} was replaced by job {}, rework that one",
            new.id
        )));
    }
    if job.stage != Stage::NeedsHuman {
        return Err(CliError::Refused(format!(
            "job {id} is in stage {}, rework needs needs-human",
            job.stage
        )));
    }
    // A park the driver can resume goes to retry. A cancelled job is revived by rework as before.
    // Parks that keep rework stay open, since a note helps the builder there.
    let park_kind = job
        .park_kind
        .as_deref()
        .and_then(factory_core::ParkKind::from_name);
    let builder_park = park_kind.is_some_and(factory_core::ParkKind::keeps_rework);
    if !force && !job.cancelled && job.park_resume.is_some() && !builder_park {
        let why = job
            .reason
            .as_deref()
            .or(job.park_summary.as_deref())
            .unwrap_or("no reason recorded");
        return Err(CliError::Refused(format!(
            "job {id} parked outside the builder ({why}); run factory retry {id}, or factory rework {id} --force <note> to send it to the builder anyway"
        )));
    }
    let kind = d.rework_kind(id)?;
    let now = now_secs();
    let line = match kind {
        factory_engine::ReworkKind::MidTask => {
            // The note is stored verbatim, so the builder gets exactly this text. A setup park adds the
            // failure output, which the builder cannot see otherwise.
            let text = if park_kind == Some(factory_core::ParkKind::SetupFailed) {
                d.rework_findings(id, note)?
            } else {
                note.to_string()
            };
            std::fs::write(d.job_dir(&job).join("rework-note.md"), text)?;
            // The reviewer of this round reads the note alone from its own file.
            let user_note = format!("user-note-r{}.md", job.round.max(1));
            std::fs::write(d.job_dir(&job).join(user_note), note)?;
            d.ledger(&job).ruling(&format!("rework note: {note}"))?;
            d.store().update_job(id, |j| {
                // A rework revives a cancelled job, so the flag goes first.
                j.cancelled = false;
                factory_engine::resume_logged(j, Stage::Build, now)?;
                // The note is the findings now, so a no-change round is not a checks case.
                j.fix_source = None;
                Ok(())
            })?;
            format!("job {id} back to build, same task")
        }
        factory_engine::ReworkKind::NextRound => {
            let new_round = job.round.max(1) + 1;
            let text = d.rework_findings(id, note)?;
            let file = format!("changes-r{new_round}.md");
            std::fs::write(d.job_dir(&job).join(file), text)?;
            // The reviewer of the new round reads the note alone from its own file.
            let user_note = format!("user-note-r{new_round}.md");
            std::fs::write(d.job_dir(&job).join(user_note), note)?;
            // A stale mid-task note must never shadow the findings of the new round.
            let _ = std::fs::remove_file(d.job_dir(&job).join("rework-note.md"));
            d.ledger(&job).ruling(&format!("rework note: {note}"))?;
            // A waived approve that never merged is replaced by this round, so its blockers get no tickets.
            if factory_engine::supersede_waivers(&d.job_dir(&job))? > 0 {
                d.ledger(&job)
                    .ruling(&format!("waiver superseded by rework round {new_round}"))?;
            }
            d.store().update_job(id, |j| {
                // A rework revives a cancelled job, so the flag goes first.
                j.cancelled = false;
                factory_engine::resume_logged(j, Stage::Build, now)?;
                j.round = new_round;
                // A rework grants a full new set of fix rounds.
                j.rework_base = new_round - 1;
                j.fix_source = Some("rework".to_string());
                j.reset_reviews();
                Ok(())
            })?;
            format!("job {id} back to build, round {new_round}")
        }
    };
    tracing::info!(
        event = "operator.rework",
        note = %factory_telemetry::cap_message(note),
        msg = "rework requested"
    );
    Ok(line)
}

/// One job of a cancel with the reason it gets.
struct CancelStep {
    job: factory_core::Job,
    reason: String,
}

fn cancel(
    ctx: &CliCtx,
    id: &str,
    reason: &str,
    force: bool,
    only: bool,
) -> Result<String, CliError> {
    let d = ctx.driver()?;
    let now = now_secs();
    let steps = d
        .store()
        .update(|board| {
            let target = board.find(id)?.clone();
            if target.stage == Stage::Merged {
                return Ok(Err(format!("job {id} is already merged")));
            }
            if let Some(new) = board.replacement_of(id) {
                return Ok(Err(format!(
                    "job {id} was replaced by job {}, cancel that one",
                    new.id
                )));
            }
            let target_index = target.series.as_ref().map_or(0, |p| p.index);
            let sid = target.series.as_ref().and_then(|p| p.id.clone());
            let mut steps = vec![CancelStep {
                job: target,
                reason: reason.to_string(),
            }];
            if let (false, Some(sid)) = (only, sid) {
                let mut later: Vec<&factory_core::Job> = board
                    .jobs
                    .iter()
                    .filter(|j| {
                        j.stage != Stage::Merged
                            && !j.cancelled
                            && j.series.as_ref().is_some_and(|p| {
                                p.id.as_deref() == Some(sid.as_str()) && p.index > target_index
                            })
                    })
                    .collect();
                later.sort_by_key(|j| j.series.as_ref().map_or(0, |p| p.index));
                steps.extend(later.into_iter().map(|j| CancelStep {
                    job: j.clone(),
                    reason: format!("plan {target_index} (job {id}) was cancelled"),
                }));
            }
            if !force {
                if let Some(busy) = steps.iter().find(|s| lease_is_live(&s.job, now)) {
                    let text = if busy.job.id == id {
                        "job has a live lease, use --force to cancel anyway".to_string()
                    } else {
                        format!(
                            "job {} has a live lease, use --force to cancel anyway",
                            busy.job.id
                        )
                    };
                    return Ok(Err(text));
                }
            }
            for step in &steps {
                let text = format!("cancelled: {}", step.reason);
                factory_engine::mark_cancelled(board.find_mut(&step.job.id)?, &text, now)?;
            }
            Ok(Ok(steps))
        })?
        .map_err(CliError::Refused)?;
    let mut out = format!("job {id} cancelled");
    for (n, step) in steps.iter().enumerate() {
        let _span = factory_engine::job_span(&step.job.id).entered();
        let cascade_from = (n > 0).then_some(id);
        factory_engine::record_cancel(&d, &step.job, &step.reason, force, cascade_from)?;
        // Only later plans are in the set, and only a job with a series id gets in.
        if let (Some(_), Some(sid)) = (
            cascade_from,
            step.job.series.as_ref().and_then(|p| p.id.as_ref()),
        ) {
            out.push_str(&format!(
                "\njob {} cancelled (later plan of {sid})",
                step.job.id
            ));
        }
    }
    // The process that held the project lease may be gone, so a forced cancel clears it for the target.
    if force {
        let _span = factory_engine::job_span(id).entered();
        let cleared = force_release_project_lease(&d.layout().state_dir, id, ctx.lock_wait)
            .map_err(|e| {
                CliError::Refused(format!(
                    "cancelled, but the project lease could not be cleared: {e}"
                ))
            })?;
        if cleared {
            out.push_str("\nproject lease released");
        }
    }
    Ok(out)
}

/// Refuses while another driver holds a live lease on the job.
fn refuse_foreign_lease(ctx: &CliCtx, job: &factory_core::Job) -> Result<(), CliError> {
    match job.lease.as_ref() {
        Some(lease) if lease.owner != ctx.owner && lease_is_live(job, now_secs()) => Err(
            CliError::Refused(format!("job {} is leased by {}", job.id, lease.owner)),
        ),
        _ => Ok(()),
    }
}

/// Removes the worktree, branch and leftover folder, then the card of a cancelled job. A merged job keeps its card.
/// Once its series is finished, every other cancelled member is cleaned too, one line each.
fn cleanup(ctx: &CliCtx, id: &str, discard: bool) -> Result<String, CliError> {
    let d = ctx.driver()?;
    let job = d.job(id)?;
    if job.stage != Stage::Merged && !job.cancelled {
        return Err(CliError::Refused(
            "cleanup only works on a merged or cancelled job".into(),
        ));
    }
    refuse_foreign_lease(ctx, &job)?;
    // The members come before the target's card goes, because the series is found through that card.
    let others = if job.cancelled && job.stage != Stage::Merged {
        finished_series_leftovers(&d.store().load()?, id)
    } else {
        Vec::new()
    };
    let mut message = cleanup_job(ctx, &job, discard)?;
    for member in others {
        let line = match cleanup_job(ctx, &member, discard) {
            Ok(line) => line,
            Err(CliError::Refused(why)) => why,
            Err(e) => return Err(e),
        };
        message.push_str(&format!("\njob {}: {line}", member.id));
    }
    Ok(message)
}

/// The cancelled, not yet cleaned members of the target's series other than the target, in index order.
/// Empty while the series has an active job or when the target has no series id.
fn finished_series_leftovers(
    board: &factory_core::Board,
    target_id: &str,
) -> Vec<factory_core::Job> {
    let Some(sid) = series_id_of(board, target_id) else {
        return Vec::new();
    };
    if !series_is_finished(board, target_id) {
        return Vec::new();
    }
    let mut members: Vec<&factory_core::Job> = board
        .jobs
        .iter()
        .filter(|j| {
            j.id != target_id
                && j.cancelled
                && j.stage != Stage::Merged
                && !j.cleaned
                && j.series.as_ref().and_then(|p| p.id.as_deref()) == Some(sid.as_str())
        })
        .collect();
    members.sort_by_key(|j| j.series.as_ref().map_or(0, |p| p.index));
    members.into_iter().cloned().collect()
}

/// Cleans the checkout of one job, marks it cleaned and removes the card of a cancelled one.
fn cleanup_job(ctx: &CliCtx, job: &factory_core::Job, discard: bool) -> Result<String, CliError> {
    let d = ctx.driver()?;
    let mut message = match factory_engine::cleanup_checkout(&d, job, discard) {
        Err(factory_engine::EngineError::Refused(why)) => return Err(CliError::Refused(why)),
        other => other?,
    };
    d.store().update_job(&job.id, |j| {
        j.cleaned = true;
        Ok(())
    })?;
    if job.cancelled && job.stage != Stage::Merged {
        match remove_cancelled_card(ctx, &job.id)? {
            None => message.push_str("; card removed from the board"),
            Some(why) => message.push_str(&format!("; card kept on the board: {why}")),
        }
    }
    Ok(message)
}

/// Takes the card of a cancelled job off the board. The job folder stays, because the next id and the daily
/// usage read it. Returns why the card stays, or None when it was removed.
fn remove_cancelled_card(ctx: &CliCtx, id: &str) -> Result<Option<String>, CliError> {
    let d = ctx.driver()?;
    let state_dir = &d.layout().state_dir;
    match project_lease_status(state_dir, now_secs()) {
        factory_engine::ProjectLeaseStatus::Held { job, .. } if job == id => {
            return Ok(Some(format!("the project lease is held by job {id}")));
        }
        factory_engine::ProjectLeaseStatus::Stale { job, .. } if job == id => {
            force_release_project_lease(state_dir, id, ctx.lock_wait).map_err(|e| {
                CliError::Refused(format!("the project lease could not be cleared: {e}"))
            })?;
        }
        _ => {}
    }
    let kept = d.store().update(|board| {
        let job = board.find(id)?;
        if lease_is_live(job, now_secs()) {
            return Ok(Some(format!("job {id} has a live lease")));
        }
        if !series_is_finished(board, &job.id) {
            let sid = series_id_of(board, &job.id).unwrap_or_default();
            return Ok(Some(format!("series {sid} still has active jobs")));
        }
        if let (Some(home), Some(project)) = (&ctx.home, &ctx.project_name) {
            let members = member_ids(board, &job.id);
            let series = series_id_of(board, &job.id);
            match factory_supervisor::queue::try_list(home) {
                Err(e) => {
                    return Ok(Some(format!("queued work could not be checked: {e}")));
                }
                Ok(items) => {
                    let queued = items.iter().any(|item| match item {
                        factory_supervisor::QueueItem::Ok(r) => {
                            queued_request_matches_series(r, project, &members)
                        }
                        factory_supervisor::QueueItem::Bad { .. } => false,
                    });
                    if queued {
                        return Ok(Some(match series {
                            Some(sid) => format!("series {sid} has queued requests"),
                            None => format!("job {} has a queued request", job.id),
                        }));
                    }
                }
            }
        }
        board.remove_job(id)?;
        Ok(None)
    })?;
    Ok(kept)
}

fn series_id_of(board: &factory_core::Board, target_id: &str) -> Option<String> {
    board
        .jobs
        .iter()
        .find(|j| j.id == target_id)
        .and_then(|j| j.series.as_ref())
        .and_then(|p| p.id.clone())
}

/// The ids of the board members of the target's series, or just the target when it has no series id.
fn member_ids(board: &factory_core::Board, target_id: &str) -> Vec<String> {
    match series_id_of(board, target_id) {
        Some(sid) => board
            .jobs
            .iter()
            .filter(|j| j.series.as_ref().and_then(|p| p.id.as_ref()) == Some(&sid))
            .map(|j| j.id.clone())
            .collect(),
        None => vec![target_id.to_string()],
    }
}

/// True when the target has no series id or no other member, or every member is merged or cancelled.
fn series_is_finished(board: &factory_core::Board, target_id: &str) -> bool {
    let Some(sid) = series_id_of(board, target_id) else {
        return true;
    };
    board
        .jobs
        .iter()
        .filter(|j| j.series.as_ref().and_then(|p| p.id.as_ref()) == Some(&sid))
        .all(|j| j.stage == Stage::Merged || j.cancelled)
}

/// True when a queued request is for this project and one of the member ids, after normalizing its job id.
fn queued_request_matches_series(
    request: &factory_supervisor::Request,
    project: &str,
    member_ids: &[String],
) -> bool {
    if request.project != project {
        return false;
    }
    match factory_core::normalize_id(&request.job) {
        Ok(job) => member_ids.contains(&job),
        Err(_) => false,
    }
}

/// Calls the tracker and writes the job folder. Refuses while another driver holds a live lease on the job.
/// A real run holds the job lease to the end, so two runs cannot file twice. A dry run takes no lease.
fn tickets(ctx: &CliCtx, id: &str, dry_run: bool) -> Result<String, CliError> {
    let d = ctx.driver()?;
    let job = d.job(id)?;
    refuse_foreign_lease(ctx, &job)?;
    let _job = if dry_run { None } else { Some(d.hold_job(id)?) };
    let tickets = render_tickets(factory_engine::tickets_step(&d, id, dry_run)?, dry_run);
    let waivers = render_tickets(
        factory_engine::waiver_tickets_step(&d, id, dry_run)?,
        dry_run,
    );
    let minors = render_tickets(
        factory_engine::minor_tickets_step(&d, id, dry_run)?,
        dry_run,
    );
    let mut text = String::new();
    let mut refused = false;
    for part in [tickets, waivers, minors] {
        let part_text = match part {
            Ok(a) => a,
            Err(CliError::Refused(a)) => {
                refused = true;
                a
            }
            Err(e) => return Err(e),
        };
        // A step with nothing to say adds no blank line.
        if !part_text.is_empty() {
            text.push_str(&part_text);
            text.push('\n');
        }
    }
    let text = text.trim_end().to_string();
    if refused {
        Err(CliError::Refused(text))
    } else {
        Ok(text)
    }
}

/// The text of a tickets report. A failed report is an error, so the exit code is non-zero.
fn render_tickets(
    report: factory_engine::TicketsReport,
    dry_run: bool,
) -> Result<String, CliError> {
    let body = report.lines.join("\n");
    if report.failed {
        return Err(CliError::Refused(body));
    }
    if dry_run && !report.skipped {
        return Ok(format!("dry run, nothing was changed\n{body}"));
    }
    Ok(body)
}

/// Takes the project lease. Refuses unless the job is merged, and refuses while another driver holds a live lease on the job.
fn kb_refresh(ctx: &CliCtx, id: &str) -> Result<String, CliError> {
    ctx.runnable()?;
    let d = ctx.driver()?;
    // An unknown or unmerged job is refused before the project lease is taken.
    let job = d.job(id)?;
    if job.stage != Stage::Merged {
        return Err(CliError::Refused(format!(
            "job {id} is not merged, the KB refresh needs a merged job"
        )));
    }
    // The refresh writes into the main checkout, so it takes the project lease like a run.
    let _project = d.hold_project(id)?;
    if let Some(lease) = job
        .lease
        .as_ref()
        .filter(|_| lease_is_live(&job, now_secs()))
    {
        if lease.owner != ctx.owner {
            return Err(CliError::Refused(format!(
                "job {id} is leased by {}",
                lease.owner
            )));
        }
    }
    Ok(d.kb_refresh(id, true)?)
}

/// Prints cache use per role and the resumed runs of every job on the board.
fn cache_tokens(ctx: &CliCtx, days: Option<u32>) -> Result<String, CliError> {
    let d = ctx.driver()?;
    let board = d.store().load()?;
    let mut files: Vec<(PathBuf, &str)> = board
        .jobs
        .iter()
        .map(|job| (d.job_dir(job).join("usage.jsonl"), job.id.as_str()))
        .collect();
    files.push((d.layout().spec_review_usage_file(), "spec-review"));
    files.push((d.layout().intake_usage_file(), "intake"));
    let mut warnings = String::new();
    let mut jobs = Vec::new();
    let (mut skipped, mut no_ts) = (0, 0);
    for (path, id) in &files {
        match crate::tokens::load_usage(path, id) {
            Ok(usage) => {
                skipped += usage.skipped;
                no_ts += usage.no_ts;
                jobs.push(usage.records);
            }
            Err(e) => warnings.push_str(&format!(
                "warning: could not read {}: {e}\n",
                path.display()
            )),
        }
    }
    let mut report = crate::tokens::cache_report(&jobs, days, now_secs() as u64);
    report.skipped = skipped;
    report.no_ts = no_ts;
    Ok(format!(
        "{warnings}{}",
        crate::tokens::render_cache(&report)
    ))
}

/// Percent of the budget used, saturating instead of overflowing.
fn budget_percent(weighted: u64, budget: u64) -> u64 {
    weighted
        .saturating_mul(100)
        .checked_div(budget)
        .unwrap_or(0)
}

fn tokens(ctx: &CliCtx, id: &str) -> Result<String, CliError> {
    let d = ctx.driver()?;
    let job = d.job(id)?;
    let t = job.tokens;
    let weighted = t.weighted();
    let budget = d.config().budget_weighted;
    let pct = budget_percent(weighted, budget);
    let usage = crate::tokens::load_usage(&d.job_dir(&job).join("usage.jsonl"), id)?;
    let records = usage.records;
    let mut aggregated = crate::tokens::aggregate(&records);
    aggregated.skipped = usage.skipped;
    let report = crate::tokens::render(id, &aggregated);
    let heading = format!("tokens for job {id}");
    let body = report
        .strip_prefix(&format!("{heading}\n"))
        .unwrap_or(report.as_str());
    let mut text = format!(
        "{heading}\n  totals\n    input           {}\n    cache_creation  {}\n    output          {}\n    cache_read      {}\n    weighted        {weighted} ({pct}% of {budget})\n\n{body}",
        t.input, t.cache_creation, t.output, t.cache_read
    );
    let detail = crate::tokens::render_detail(&records);
    if !detail.is_empty() {
        text.push('\n');
        text.push_str(detail.trim_end());
    }
    if crate::tokens::under_counted(&records) {
        text.push_str("\n  note: output under-counted, some lines predate the corrected count");
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignored_key_warnings_lists_each_set_key() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("config.toml");
        std::fs::write(&file, "commit_batch = false\ncommit_model = \"x\"\n").expect("write");
        assert_eq!(
            ignored_key_warnings(&file),
            [
                "warning: commit_model has no effect, the driver writes commit messages",
                "warning: commit_batch has no effect, the driver writes commit messages",
            ]
        );
        assert!(ignored_key_warnings(&dir.path().join("none.toml")).is_empty());
    }

    #[test]
    fn tokens_percent_does_not_overflow_on_huge_totals() {
        assert_eq!(budget_percent(u64::MAX, 100), u64::MAX / 100);
        assert_eq!(budget_percent(5, 0), 0);
    }

    #[test]
    fn runner_kind_follows_agent_cli() {
        assert_eq!(runner_kind(None), AgentCli::Claude);
        let mut cfg = Config::default();
        assert_eq!(runner_kind(Some(&cfg)), AgentCli::Claude);
        cfg.agent_cli = Some("codex".to_string());
        assert_eq!(runner_kind(Some(&cfg)), AgentCli::Codex);
    }

    #[test]
    fn api_key_source_follows_the_config() {
        assert_eq!(api_key_source(None), ApiKeySource::Default);
        let mut cfg = Config::default();
        assert_eq!(api_key_source(Some(&cfg)), ApiKeySource::Default);
        cfg.allow_api_key = Some(true);
        assert_eq!(api_key_source(Some(&cfg)), ApiKeySource::Env);
        cfg.allow_api_key = Some(false);
        assert_eq!(api_key_source(Some(&cfg)), ApiKeySource::Deny);
        cfg.allow_api_key = None;
        cfg.api_key_file = Some("/keys/rocket.key".to_string());
        assert_eq!(
            api_key_source(Some(&cfg)),
            ApiKeySource::File(PathBuf::from("/keys/rocket.key"))
        );
    }

    #[test]
    fn a_head_that_moves_before_the_lease_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store =
            factory_engine::BoardStore::new(&dir.path().join("board.json"), DEFAULT_LOCK_WAIT);
        let a = "a".repeat(40);
        let b = "b".repeat(40);
        let mut job = factory_core::Job::new("012", "d", "s", "2026-10-16", "f", 1.0);
        job.head = Some(a.clone());
        store
            .update(|board| {
                board.jobs.push(job);
                Ok(())
            })
            .expect("store job");
        refuse_if_moved(&store, "012", Some(&a)).expect("same head");
        refuse_if_moved(&store, "012", None).expect("no head named");
        store
            .update_job("012", |j| {
                j.head = Some(b.clone());
                Ok(())
            })
            .expect("move job");
        let err = refuse_if_moved(&store, "012", Some(&a)).expect_err("moved");
        assert!(
            err.to_string().contains("moved from aaaaaaa to bbbbbbb"),
            "{err}"
        );
        refuse_if_moved(&store, "012", Some(&b)).expect("new head");
        store
            .update_job("012", |j| {
                j.head = None;
                Ok(())
            })
            .expect("clear head");
        let err = refuse_if_moved(&store, "012", Some(&b)).expect_err("no head");
        assert!(err.to_string().contains("lost its head"), "{err}");
    }

    #[test]
    fn a_head_that_moves_while_the_leases_are_taken_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store =
            factory_engine::BoardStore::new(&dir.path().join("board.json"), DEFAULT_LOCK_WAIT);
        let a = "a".repeat(40);
        let mut job = factory_core::Job::new("012", "d", "s", "2026-10-16", "f", 1.0);
        job.head = Some(a.clone());
        store
            .update(|board| {
                board.jobs.push(job);
                Ok(())
            })
            .expect("store job");
        let held = take_leases_then_recheck(|| Ok(7), &store, "012", Some(&a)).expect("unmoved");
        assert_eq!(held, 7);
        let err = take_leases_then_recheck(
            || {
                store
                    .update_job("012", |j| {
                        j.head = Some("b".repeat(40));
                        Ok(())
                    })
                    .expect("move job while waiting");
                Ok(())
            },
            &store,
            "012",
            Some(&a),
        )
        .expect_err("moved");
        assert!(
            err.to_string().contains("moved from aaaaaaa to bbbbbbb"),
            "{err}"
        );
    }

    #[test]
    fn rework_notes_are_one_short_line() {
        assert!(validate_rework_note("all green").is_ok());
        assert!(validate_rework_note("").is_err());
        assert!(validate_rework_note("two\nlines").is_err());
        assert!(validate_rework_note(&"x".repeat(201)).is_err());
        assert!(validate_rework_note(&"x".repeat(200)).is_ok());
    }
}

#[cfg(test)]
mod tickets_tests {
    use super::*;
    use factory_engine::TicketsReport;

    fn report(lines: &[&str], failed: bool, skipped: bool) -> TicketsReport {
        TicketsReport {
            lines: lines.iter().map(|s| s.to_string()).collect(),
            failed,
            skipped,
        }
    }

    #[test]
    fn a_good_report_prints_its_lines() {
        let text = render_tickets(
            report(&["created #201: A", "closed #76"], false, false),
            false,
        )
        .expect("ok");
        assert_eq!(text, "created #201: A\nclosed #76");
    }

    #[test]
    fn a_dry_run_says_so() {
        let text = render_tickets(report(&["would close #76"], false, false), true).expect("ok");
        assert!(text.starts_with("dry run, nothing was changed"), "{text}");
        assert!(text.contains("would close #76"));
    }

    #[test]
    fn a_skipped_report_is_not_an_error() {
        let text = render_tickets(
            report(&["skipped: job 001 is not merged"], false, true),
            false,
        )
        .expect("ok");
        assert!(text.contains("skipped"));
    }

    #[test]
    fn a_failed_report_is_an_error_with_all_lines() {
        let err = render_tickets(
            report(
                &["created #201: A", "failed: comment on #76: boom"],
                true,
                false,
            ),
            false,
        )
        .expect_err("failed");
        let message = err.to_string();
        assert!(
            message.contains("created #201: A") && message.contains("comment on #76: boom"),
            "{message}"
        );
    }
}
