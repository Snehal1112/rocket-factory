//! factoryd: the supervisor daemon. It runs queued factory requests, a few at a time.

use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand};
use factory_core::version::{self, FACTORY_VERSION};
use factory_core::{Home, HomeConfig};
use factory_supervisor::admit;
use factory_supervisor::api::{ApiDeps, ApiServer};
use factory_supervisor::lock::stop_file;
use factory_supervisor::token;
use factory_supervisor::version_check;
use factory_supervisor::{
    pid_alive, queue, records, InstanceLock, Outcome, ProcessFactoryCli, ProcessSpawner, QueueItem,
    Supervisor,
};

const DEFAULT_INTERVAL_MS: u64 = 2000;
const RECENT_RESULTS: usize = 10;

#[derive(Parser)]
#[command(name = "factoryd", version, about = "Runs queued factory requests")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the supervisor loop.
    Run {
        #[arg(long, default_value_t = DEFAULT_INTERVAL_MS)]
        interval_ms: u64,
        /// Do one tick and exit.
        #[arg(long)]
        once: bool,
    },
    /// Show the queue, the running children and the last results.
    Status,
    /// Ask a running instance to stop. Running children keep running.
    Stop,
    /// Exit 0 when a factoryd runs for this home, else exit 1. Prints nothing.
    IsRunning,
    /// Add a request to the queue.
    Enqueue {
        #[arg(long)]
        project: String,
        #[arg(long)]
        job: String,
        #[arg(long)]
        series: bool,
        #[arg(long, conflicts_with = "series")]
        approve: bool,
        /// Queue a retry of a parked job at its resume stage. A job that cannot be retried is refused here.
        #[arg(long, conflicts_with_all = ["approve", "series"])]
        retry: bool,
    },
}

/// Queues one request and returns its id. Each action passes the checks of the API's route.
fn enqueue(
    home: &Home,
    project: &str,
    job: &str,
    series: bool,
    approve: bool,
    retry: bool,
    now: u64,
) -> Result<String, String> {
    if retry {
        return admit::queue_retry(home, project, job, now).map_err(|e| e.to_string());
    }
    if approve {
        return admit::queue_approve(home, project, job, false, None, None, None, now)
            .map_err(|e| e.to_string());
    }
    admit::queue_run(home, project, job, series, now).map_err(|e| e.to_string())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Prints the version mismatch on stderr and logs it once.
fn report_mismatch(text: &str) {
    eprintln!("warning: {text}");
    tracing::warn!(event = "sup.warn", msg = text);
}

fn run(home: Home, interval_ms: u64, once: bool) -> Result<(), String> {
    if let Err(e) = version::stamp(&home, FACTORY_VERSION) {
        eprintln!("note: version marker not written: {e}");
    }
    let cfg = HomeConfig::load(&home).map_err(|e| e.to_string())?;
    let target = factory_telemetry::LogTarget {
        path: home.factoryd_log_file(),
        project: None,
        scope: factory_telemetry::Scope::Factoryd,
    };
    let env = std::env::var("FACTORY_LOG").ok();
    let _log = match factory_telemetry::init(target, "info", env.as_deref()) {
        Ok(guard) => {
            if let Some(note) = guard.note() {
                eprintln!("note: FACTORY_LOG ignored: {note}");
            }
            Some(guard)
        }
        Err(e) => {
            eprintln!("note: log disabled: {e}");
            None
        }
    };
    let spawner = ProcessSpawner::from_env().map_err(|e| e.to_string())?;
    let spawner_bin = spawner.bin().to_path_buf();
    if let Some(text) = version_check::mismatch(spawner.bin(), FACTORY_VERSION) {
        report_mismatch(&text);
    }
    // The supervisor holds the instance lock for its whole life.
    let mut sup = Supervisor::new_locked(home.clone(), Box::new(spawner), Box::new(now_ms))
        .map_err(|e| e.to_string())?;
    // A stop file left from an earlier run must not end this one. It is cleared only under the lock.
    let _ = std::fs::remove_file(stop_file(&home));
    sup.set_max_parallel(cfg.max_parallel);
    if once {
        let report = sup.tick().map_err(|e| e.to_string())?;
        factory_supervisor::supervisor::log_report(&report, &mut std::collections::HashSet::new());
        println!(
            "started {}, finished {}, rejected {}",
            report.started.len(),
            report.finished.len(),
            report.rejected.len()
        );
        return Ok(());
    }
    // A bind failure ends factoryd here, before any job is taken.
    let listen: std::net::SocketAddr = cfg
        .listen
        .parse()
        .map_err(|e| format!("listen {:?}: {e}", cfg.listen))?;
    token::ensure(&home).map_err(|e| e.to_string())?;
    let cli = ProcessFactoryCli::from_env().map_err(|e| e.to_string())?;
    let bin = spawner_bin.clone();
    let deps = ApiDeps {
        now_ms: std::sync::Arc::new(now_ms),
        cli: std::sync::Arc::new(cli),
        factory_version: std::sync::Arc::new(move || version_check::binary_version(&bin)),
    };
    let api = ApiServer::start(home.clone(), listen, deps).map_err(|e| e.to_string())?;
    println!("api listening on {}", api.addr);
    let stop_home = home.clone();
    sup.run_loop(
        factory_supervisor::supervisor::clamp_interval(Duration::from_millis(interval_ms)),
        &move || Supervisor::stop_requested(&stop_home),
    );
    api.stop();
    Ok(())
}

fn describe(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Merged => "merged".to_string(),
        Outcome::NeedsHuman { reason } => format!("needs-human: {reason}"),
        Outcome::Failed { code, stderr_tail } => {
            let last = stderr_tail.lines().last().unwrap_or("");
            format!(
                "failed (code {}) {last}",
                code.map(|c| c.to_string()).unwrap_or_else(|| "none".into())
            )
        }
        Outcome::Lost { reason } => format!("lost: {reason}"),
        Outcome::Rejected { reason } => format!("rejected: {reason}"),
    }
}

/// The version mismatch with the factory binary, for `status`. Never an error.
fn status_mismatch() -> Option<String> {
    ProcessSpawner::from_env()
        .ok()
        .and_then(|s| version_check::mismatch(s.bin(), FACTORY_VERSION))
}

fn status(home: &Home, mismatch: Option<&str>) -> String {
    let mut out = String::new();
    let limit = HomeConfig::load(home)
        .ok()
        .and_then(|c| c.daily_budget_weighted);
    if let Some(b) = factory_supervisor::daily::status(home, limit, now_ms()) {
        out.push_str(&factory_supervisor::daily::status_line(&b));
        out.push('\n');
    }
    out.push_str("Queue:\n");
    let items = queue::list(home);
    if items.is_empty() {
        out.push_str("  (empty)\n");
    }
    for item in items {
        match item {
            QueueItem::Ok(r) => out.push_str(&format!(
                "  {} {} {} job {}\n",
                r.id,
                r.project,
                r.action.name(),
                r.job
            )),
            QueueItem::Bad { file, reason } => out.push_str(&format!("  bad {file}: {reason}\n")),
        }
    }
    out.push_str("Running:\n");
    let now = now_ms();
    let mut any = false;
    for child in records::read_children(home) {
        any = true;
        match child {
            Ok(c) => {
                let age = now.saturating_sub(c.started_ms) / 1000;
                let state = if pid_alive(c.pid) {
                    ""
                } else {
                    " (ended, waiting for the supervisor)"
                };
                out.push_str(&format!(
                    "  {} job {} pid {} age {age}s{state}\n",
                    c.project, c.job, c.pid
                ));
            }
            Err(reason) => out.push_str(&format!("  bad record: {reason}\n")),
        }
    }
    if !any {
        out.push_str("  (none)\n");
    }
    out.push_str("Results:\n");
    let mut results: Vec<_> = records::read_results(home).into_iter().flatten().collect();
    results.sort_by(|a, b| {
        b.finished_ms
            .cmp(&a.finished_ms)
            .then_with(|| b.request_id.cmp(&a.request_id))
    });
    if results.is_empty() {
        out.push_str("  (none)\n");
    }
    for r in results.into_iter().take(RECENT_RESULTS) {
        out.push_str(&format!(
            "  {} {} job {}: {}\n",
            r.request_id,
            r.project,
            r.job,
            describe(&r.outcome)
        ));
    }
    if let Some(m) = mismatch {
        out.push_str(&format!("warning: {m}\n"));
    }
    out.push_str(&format!("factoryd {FACTORY_VERSION}\n"));
    out
}

/// True while some factoryd holds the instance lock of this home.
fn is_running(home: &Home) -> bool {
    InstanceLock::running(home).is_some()
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Cmd::IsRunning = cli.cmd {
        return match Home::from_env() {
            Ok(home) if is_running(&home) => ExitCode::SUCCESS,
            _ => ExitCode::from(1),
        };
    }
    let result = Home::from_env().map_err(|e| e.to_string()).and_then(|home| {
        version::check(&home, FACTORY_VERSION).map_err(|e| e.to_string())?;
        Ok(home)
    }).and_then(|home| match cli.cmd {
        Cmd::Run { interval_ms, once } => run(home, interval_ms, once),
        Cmd::Status => {
            print!("{}", status(&home, status_mismatch().as_deref()));
            Ok(())
        }
        Cmd::Stop => {
            let dir = home.run_dir();
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            std::fs::write(stop_file(&home), b"").map_err(|e| e.to_string())?;
            match InstanceLock::running(&home) {
                Some(pid) => println!("stop requested, factoryd pid {pid} will end after its current tick; running jobs keep running"),
                None => println!("no factoryd is running; the stop file is removed when the next one starts"),
            }
            Ok(())
        }
        Cmd::IsRunning => Ok(()),
        Cmd::Enqueue { project, job, series, approve, retry } => {
            println!("{}", enqueue(&home, &project, &job, series, approve, retry, now_ms())?);
            Ok(())
        }
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("factoryd: {e}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use factory_supervisor::request::{Action, Request};

    #[test]
    fn report_mismatch_logs_a_sup_warn() {
        let text = "factory binary /x/factory is 0.1.1, factoryd is 0.1.2";
        let ((), lines) = factory_telemetry::capture("info", || report_mismatch(text));
        let warns: Vec<_> = lines.iter().filter(|l| l["event"] == "sup.warn").collect();
        assert_eq!(warns.len(), 1, "{lines:?}");
        assert_eq!(warns[0]["level"], "warn");
        assert_eq!(warns[0]["msg"], text);
    }

    #[test]
    fn version_flag_prints_the_workspace_version() {
        let err = Cli::try_parse_from(["factoryd", "--version"])
            .err()
            .expect("prints the version");
        assert_eq!(err.kind(), clap::error::ErrorKind::DisplayVersion);
        let text = err.to_string();
        assert!(text.contains("factoryd "), "{text}");
        assert!(text.contains(env!("CARGO_PKG_VERSION")), "{text}");
    }

    #[test]
    fn status_shows_the_daily_budget_only_with_a_limit() {
        let t = tempfile::tempdir().expect("tempdir");
        let home = Home::at(t.path().to_path_buf());
        assert!(!status(&home, None).contains("daily budget"));
        std::fs::write(home.config_file(), "daily_budget_weighted = 1000\n").expect("config");
        let text = status(&home, None);
        assert!(
            text.starts_with("daily budget: 0 of 1000 weighted tokens today (0%), resets at "),
            "{text}"
        );
        assert!(
            text.ends_with(&format!("factoryd {}\n", env!("CARGO_PKG_VERSION"))),
            "{text}"
        );
    }

    #[test]
    fn status_ends_with_the_factoryd_version_line() {
        let t = tempfile::tempdir().expect("tempdir");
        let home = Home::at(t.path().to_path_buf());
        let text = status(&home, None);
        assert_eq!(
            text.lines().last(),
            Some(format!("factoryd {}", env!("CARGO_PKG_VERSION")).as_str()),
            "{text}"
        );
        assert!(text.starts_with("Queue:\n"), "{text}");
    }

    #[test]
    fn status_warns_on_a_mismatch() {
        let t = tempfile::tempdir().expect("tempdir");
        let home = Home::at(t.path().to_path_buf());
        let text = status(
            &home,
            Some("factory binary /x/factory is 0.1.1, factoryd is 0.1.2"),
        );
        let lines: Vec<&str> = text.lines().collect();
        let n = lines.len();
        assert!(n >= 2, "{text}");
        assert_eq!(
            lines[n - 2],
            "warning: factory binary /x/factory is 0.1.1, factoryd is 0.1.2"
        );
        assert_eq!(lines[n - 1], format!("factoryd {FACTORY_VERSION}"));
        assert!(!status(&home, None).contains("warning:"));
    }

    #[test]
    fn status_keeps_the_budget_first_with_a_mismatch() {
        let t = tempfile::tempdir().expect("tempdir");
        let home = Home::at(t.path().to_path_buf());
        std::fs::write(home.config_file(), "daily_budget_weighted = 1000\n").expect("config");
        let text = status(&home, Some("cannot read the version of /x/factory: gone"));
        assert!(
            text.starts_with("daily budget: 0 of 1000 weighted tokens today (0%), resets at "),
            "{text}"
        );
        let lines: Vec<&str> = text.lines().collect();
        let n = lines.len();
        assert_eq!(
            lines[n - 2],
            "warning: cannot read the version of /x/factory: gone"
        );
        assert_eq!(lines[n - 1], format!("factoryd {FACTORY_VERSION}"));
    }

    #[test]
    fn enqueue_retry_conflicts_with_approve_and_series() {
        let base = [
            "factoryd",
            "enqueue",
            "--project",
            "p",
            "--job",
            "001",
            "--retry",
        ];
        assert!(Cli::try_parse_from(base).is_ok());
        for extra in ["--approve", "--series"] {
            let args: Vec<&str> = base.iter().copied().chain([extra]).collect();
            let err = Cli::try_parse_from(args).err().expect("refused");
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::ArgumentConflict,
                "{extra}"
            );
        }
    }

    #[test]
    fn enqueue_retry_refuses_an_unknown_project_and_queues_nothing() {
        let t = tempfile::tempdir().expect("tempdir");
        let home = Home::at(t.path().to_path_buf());
        let err = enqueue(&home, "nope", "1", false, false, true, 1).expect_err("refused");
        assert_eq!(err, "no project named nope");
        assert!(queue::list(&home).is_empty());
    }

    #[test]
    fn enqueue_refuses_an_unknown_project_for_run_and_approve() {
        let t = tempfile::tempdir().expect("tempdir");
        let home = Home::at(t.path().to_path_buf());
        for approve in [false, true] {
            let err = enqueue(&home, "nope", "1", false, approve, false, 1).expect_err("refused");
            assert_eq!(err, "no project named nope");
        }
        assert!(queue::list(&home).is_empty());
    }

    #[test]
    fn enqueue_approve_conflicts_with_series() {
        let err = Cli::try_parse_from([
            "factoryd",
            "enqueue",
            "--project",
            "p",
            "--job",
            "001",
            "--approve",
            "--series",
        ])
        .err()
        .expect("refused");
        assert_eq!(err.kind(), clap::error::ErrorKind::ArgumentConflict);
    }

    #[test]
    fn status_shows_the_action_of_a_queued_request() {
        let t = tempfile::tempdir().expect("tempdir");
        let home = Home::at(t.path().to_path_buf());
        let req = Request::new("p", Action::Approve, "001", false, 1).expect("req");
        queue::enqueue(&home, &req).expect("enqueue");
        let text = status(&home, None);
        assert!(
            text.contains(&format!("  {} p approve job 001\n", req.id)),
            "{text}"
        );
    }

    #[test]
    fn is_running_follows_the_instance_lock() {
        let t = tempfile::tempdir().expect("tempdir");
        let home = Home::at(t.path().to_path_buf());
        assert!(!is_running(&home));
        let lock = InstanceLock::acquire(&home).expect("lock");
        assert!(is_running(&home));
        drop(lock);
        assert!(!is_running(&home));
    }
}
