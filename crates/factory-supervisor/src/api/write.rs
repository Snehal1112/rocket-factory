//! The write endpoints: create a job, approve it, retry it, send a rework note, cancel it.
//!
//! A request body is untrusted. Everything is checked before a process starts or a request is queued.
//! The stage rules stay in factory-cli, which runs as a child. Only the approve and retry pre-checks read the board.

use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use factory_core::project;
use factory_core::{slugify, Config, Home, Layout};
use serde::Deserialize;
use serde_json::json;

use crate::admit::{self, Refusal};
use crate::api::http::{error_response, ApiResponse, MAX_BODY};
use crate::api::ApiDeps;
use crate::factory_cli::CliOutput;
use crate::request::{validate_job, Action, Request};

const MAX_NOTE: usize = 200;
const MAX_PATH: usize = 4096;
const TAIL_CHARS: usize = 800;
const DEFAULT_REASON: &str = "cancelled by user";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateBody {
    spec: String,
    plans: String,
    model: Option<String>,
    feature: Option<String>,
    run: Option<bool>,
    series: Option<bool>,
    slug: Option<String>,
    accept_spec: Option<String>,
    one_job: Option<bool>,
    accept_over_budget: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReworkBody {
    note: String,
    force: Option<bool>,
}

/// A retry takes no fields. The empty struct still refuses unknown ones.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RetryBody {}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ApproveBody {
    without_review: Option<bool>,
    waive_reason: Option<String>,
    override_reason: Option<String>,
    head: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct CancelBody {
    reason: Option<String>,
    force: Option<bool>,
    only: Option<bool>,
}

fn bad(message: &str) -> ApiResponse {
    error_response(400, "bad_request", message)
}

fn parse<T: for<'de> Deserialize<'de>>(body: &[u8]) -> Result<T, ApiResponse> {
    if body.len() > MAX_BODY {
        return Err(bad("the request body is too large"));
    }
    serde_json::from_slice(body).map_err(|e| bad(&format!("the request body is not valid: {e}")))
}

/// The HTTP answer for a refused request.
fn refusal(r: Refusal) -> ApiResponse {
    match r {
        Refusal::BadRequest(m) => bad(&m),
        Refusal::NotFound(m) => error_response(404, "not_found", &m),
        Refusal::Disabled(m) => error_response(409, "project_disabled", &m),
        Refusal::Conflict(m) => error_response(409, "conflict", &m),
        Refusal::Failed(m) => error_response(500, "failed", &m),
    }
}

/// The layout of a project that can take work. A missing project is `not_found`, a broken one `project_disabled`.
fn enabled(home: &Home, name: &str) -> Result<Layout, ApiResponse> {
    admit::project_layout(home, name).map_err(refusal)
}

fn job_id(raw: &str) -> Result<String, ApiResponse> {
    admit::job_id(raw).map_err(refusal)
}

/// One non-empty line of at most 200 characters.
fn one_line(text: &str, what: &str) -> Result<(), ApiResponse> {
    if text.trim().is_empty() {
        return Err(bad(&format!("the {what} is empty")));
    }
    if text.contains('\n') || text.contains('\r') {
        return Err(bad(&format!("the {what} must be one line")));
    }
    if text.chars().count() > MAX_NOTE {
        return Err(bad(&format!(
            "the {what} is longer than {MAX_NOTE} characters"
        )));
    }
    if text.contains('\0') {
        return Err(bad(&format!("the {what} has a NUL character")));
    }
    Ok(())
}

/// `[a-z0-9][a-z0-9-]{0,63}`.
fn valid_slug(slug: &str) -> bool {
    let mut chars = slug.chars();
    slug.len() <= 64
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The plans folder name without a leading `YYYY-MM-DD-`, as a slug. Nothing usable gives `None`.
fn derive_slug(plans: &Path) -> Option<String> {
    let name = plans.file_name()?.to_string_lossy().into_owned();
    let b = name.as_bytes();
    let dated = b.len() > 11
        && b[10] == b'-'
        && b[..10].iter().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                *c == b'-'
            } else {
                c.is_ascii_digit()
            }
        });
    let rest = if dated { &name[11..] } else { name.as_str() };
    if !rest.chars().any(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(slugify(rest)).filter(|s| valid_slug(s))
}

fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 64
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

/// An absolute path without `..` that exists, as a canonical path.
fn existing_path(raw: &str, what: &str, want_dir: bool) -> Result<PathBuf, ApiResponse> {
    if raw.is_empty() || raw.len() > MAX_PATH || raw.contains('\0') {
        return Err(bad(&format!("the {what} path is not valid")));
    }
    let path = Path::new(raw);
    if !path.is_absolute() {
        return Err(bad(&format!("the {what} path must be absolute")));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(bad(&format!("the {what} path must not contain ..")));
    }
    let canonical =
        std::fs::canonicalize(path).map_err(|_| bad(&format!("the {what} path does not exist")))?;
    let ok = if want_dir {
        canonical.is_dir()
    } else {
        canonical.is_file()
    };
    if !ok {
        return Err(bad(&format!(
            "the {what} path must be {}",
            if want_dir { "a folder" } else { "a file" }
        )));
    }
    Ok(canonical)
}

/// The last lines of what a command printed, cut to a size that fits an error message.
fn tail(text: &str) -> String {
    let text = text.trim();
    let count = text.chars().count();
    if count <= TAIL_CHARS {
        return text.to_string();
    }
    text.chars().skip(count - TAIL_CHARS).collect()
}

/// Maps a finished command. Exit code 1 is a refusal by the command, other codes are failures.
fn finished(
    out: Result<CliOutput, crate::factory_cli::CliSpawnError>,
    refusal_is_conflict: bool,
) -> Result<CliOutput, ApiResponse> {
    match out {
        Err(e) => Err(error_response(500, "failed", &e.to_string())),
        Ok(o) if o.code == 0 => Ok(o),
        Ok(o) => {
            let why = if o.stderr.trim().is_empty() {
                tail(&o.stdout)
            } else {
                tail(&o.stderr)
            };
            if refusal_is_conflict && o.code == 1 {
                Err(error_response(409, "conflict", &why))
            } else {
                Err(error_response(500, "failed", &why))
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn enqueue(
    home: &Home,
    deps: &ApiDeps,
    name: &str,
    action: Action,
    job: &str,
    series: bool,
    without_review: bool,
    waive_reason: Option<&str>,
) -> Result<String, ApiResponse> {
    let mut req = Request::new(name, action, job, series, (deps.now_ms)())
        .map_err(|e| bad(&e.to_string()))?;
    if without_review {
        req = req.without_review().map_err(|e| bad(&e.to_string()))?;
    }
    if let Some(reason) = waive_reason {
        req = req.waive(reason).map_err(|e| bad(&e.to_string()))?;
    }
    admit::enqueue(home, &req).map_err(refusal)?;
    Ok(req.id)
}

/// `created job 001 in <dir>` gives `001`.
fn created_id(stdout: &str) -> Option<String> {
    let rest = stdout
        .lines()
        .find_map(|l| l.trim().strip_prefix("created job "))?;
    let id = rest.split_whitespace().next()?;
    validate_job(id).ok()?;
    Some(id.to_string())
}

/// How long the create call may run: the project's `stall_minutes` plus two minutes, because
/// `factory new` runs the spec reviewer. Settings that cannot be read give the default.
fn create_timeout(home: &Home, name: &str) -> Duration {
    let stall = project::get(home, name)
        .ok()
        .and_then(|file| {
            let base = file
                .base_branch()
                .unwrap_or_else(|| Config::default().base_branch);
            let repo = factory_git::Repo::open_top(&file.repo)
                .ok()?
                .with_base_branch(&base);
            factory_core::resolve(home, name, &factory_engine::RepoTip(&repo)).ok()
        })
        .map_or(Config::default().stall_minutes, |r| r.config.stall_minutes);
    Duration::from_secs((u64::from(stall) + 2) * 60)
}

/// True when a line of the command's message (stderr, or stdout when stderr is blank) starts with
/// the budget refusal text.
fn needs_consent(out: &CliOutput) -> bool {
    let text = if out.stderr.trim().is_empty() {
        &out.stdout
    } else {
        &out.stderr
    };
    text.lines()
        .any(|l| l.trim_start().starts_with(factory_engine::NEEDS_CONSENT))
}

/// `POST /projects/{p}/jobs`.
pub fn create(home: &Home, deps: &ApiDeps, name: &str, body: &[u8]) -> ApiResponse {
    match create_inner(home, deps, name, body) {
        Ok(r) | Err(r) => r,
    }
}

fn create_inner(
    home: &Home,
    deps: &ApiDeps,
    name: &str,
    body: &[u8],
) -> Result<ApiResponse, ApiResponse> {
    enabled(home, name)?;
    let b: CreateBody = parse(body)?;
    let one_job = b.one_job == Some(true);
    let accept_over_budget = b.accept_over_budget == Some(true);
    if accept_over_budget && !one_job {
        return Err(bad("accept_over_budget needs one_job"));
    }
    let spec = existing_path(&b.spec, "spec", false)?;
    let plans = existing_path(&b.plans, "plans", true)?;
    if let Some(m) = &b.model {
        if !valid_model(m) {
            return Err(bad(
                "the model may use letters, digits, . _ - and at most 64 characters",
            ));
        }
    }
    let slug = match &b.slug {
        Some(s) if valid_slug(s) => s.clone(),
        Some(_) => return Err(bad("the slug must match [a-z0-9][a-z0-9-]{0,63}")),
        None => derive_slug(&plans)
            .ok_or_else(|| bad("no slug can be derived from the plans folder name, send a slug"))?,
    };
    let feature = b.feature.clone().unwrap_or_else(|| slug.clone());
    one_line(&feature, "feature")?;
    if let Some(reason) = &b.accept_spec {
        one_line(reason, "accept-spec reason")?;
    }
    // Options go first and values are joined to their flag, so no value can pass for an option.
    let mut args = vec![
        "new".to_string(),
        format!("--plans={}", plans.display()),
        format!("--spec={}", spec.display()),
    ];
    if let Some(m) = &b.model {
        args.push(format!("--model={m}"));
    }
    if let Some(reason) = &b.accept_spec {
        args.push(format!("--accept-spec={reason}"));
    }
    if one_job {
        args.push("--one-job".to_string());
    }
    if accept_over_budget {
        args.push("--accept-over-budget".to_string());
    }
    args.extend(["--".to_string(), slug, feature]);
    let run = deps
        .cli
        .run_with_timeout(name, &args, create_timeout(home, name));
    // A spec refusal ends with the shared override hint, so it is a conflict the caller can resolve.
    // So is a budget refusal, which starts a line. The CLI may print `note:` lines before it.
    let hint = factory_engine::SPEC_OVERRIDE_HINT;
    let refused = matches!(&run, Ok(o) if o.code == 1
        && (o.stderr.contains(hint) || o.stdout.contains(hint) || needs_consent(o)));
    let out = finished(run, refused)?;
    let job = created_id(&out.stdout).ok_or_else(|| {
        error_response(
            500,
            "failed",
            &format!(
                "the job was created but its id is unknown: {}",
                tail(&out.stdout)
            ),
        )
    })?;
    let request_id = if b.run.unwrap_or(true) {
        Some(
            enqueue(
                home,
                deps,
                name,
                Action::Run,
                &job,
                b.series.unwrap_or(true),
                false,
                None,
            )
            .map_err(|e| {
                let why = e.body["error"]["message"]
                    .as_str()
                    .unwrap_or("")
                    .to_string();
                error_response(
                    e.status,
                    e.body["error"]["code"].as_str().unwrap_or("failed"),
                    &format!("job {job} was created but not queued: {why}"),
                )
            })?,
        )
    } else {
        None
    };
    Ok(ApiResponse {
        status: 201,
        body: json!({"job": job, "requestId": request_id}),
    })
}

/// `POST /projects/{p}/jobs/{id}/approve`.
pub fn approve(home: &Home, deps: &ApiDeps, name: &str, id: &str, body: &[u8]) -> ApiResponse {
    match approve_inner(home, deps, name, id, body) {
        Ok(r) | Err(r) => r,
    }
}

fn approve_inner(
    home: &Home,
    deps: &ApiDeps,
    name: &str,
    id: &str,
    body: &[u8],
) -> Result<ApiResponse, ApiResponse> {
    enabled(home, name)?;
    let id = job_id(id)?;
    // No body at all means the defaults.
    let b: ApproveBody = if body.is_empty() {
        ApproveBody::default()
    } else {
        parse(body)?
    };
    let without_review = b.without_review.unwrap_or(false);
    if let Some(reason) = &b.waive_reason {
        one_line(reason, "waive reason")?;
    }
    if let Some(reason) = &b.override_reason {
        one_line(reason, "override reason")?;
        if without_review {
            return Err(bad("override_reason and without_review cannot be combined"));
        }
    }
    let request_id = admit::queue_approve(
        home,
        name,
        &id,
        without_review,
        b.waive_reason.as_deref(),
        b.override_reason.as_deref(),
        b.head.as_deref(),
        (deps.now_ms)(),
    )
    .map_err(refusal)?;
    Ok(ApiResponse {
        status: 202,
        body: json!({"requestId": request_id}),
    })
}

/// `POST /projects/{p}/jobs/{id}/retry`.
pub fn retry(home: &Home, deps: &ApiDeps, name: &str, id: &str, body: &[u8]) -> ApiResponse {
    match retry_inner(home, deps, name, id, body) {
        Ok(r) | Err(r) => r,
    }
}

fn retry_inner(
    home: &Home,
    deps: &ApiDeps,
    name: &str,
    id: &str,
    body: &[u8],
) -> Result<ApiResponse, ApiResponse> {
    // The project and the job id are checked before the body, as in the other write routes.
    enabled(home, name)?;
    job_id(id)?;
    // No body at all means the defaults.
    if !body.is_empty() {
        parse::<RetryBody>(body)?;
    }
    // The child would refuse a bad retry, and nobody reads a child's refusal, so answer here.
    let request_id = admit::queue_retry(home, name, id, (deps.now_ms)()).map_err(refusal)?;
    Ok(ApiResponse {
        status: 202,
        body: json!({"requestId": request_id}),
    })
}

/// `POST /projects/{p}/jobs/{id}/rework`.
pub fn rework(home: &Home, deps: &ApiDeps, name: &str, id: &str, body: &[u8]) -> ApiResponse {
    match rework_inner(home, deps, name, id, body) {
        Ok(r) | Err(r) => r,
    }
}

fn rework_inner(
    home: &Home,
    deps: &ApiDeps,
    name: &str,
    id: &str,
    body: &[u8],
) -> Result<ApiResponse, ApiResponse> {
    enabled(home, name)?;
    let id = job_id(id)?;
    let b: ReworkBody = parse(body)?;
    one_line(&b.note, "rework note")?;
    // After `--` the note cannot pass for an option, even when it starts with a dash.
    let mut args = vec!["rework".to_string()];
    if b.force.unwrap_or(false) {
        args.push("--force".to_string());
    }
    args.extend(["--".to_string(), id, b.note]);
    let out = finished(deps.cli.run(name, &args), true)?;
    Ok(ApiResponse::ok(json!({"output": out.stdout})))
}

/// `POST /projects/{p}/jobs/{id}/cancel`.
pub fn cancel(home: &Home, deps: &ApiDeps, name: &str, id: &str, body: &[u8]) -> ApiResponse {
    match cancel_inner(home, deps, name, id, body) {
        Ok(r) | Err(r) => r,
    }
}

fn cancel_inner(
    home: &Home,
    deps: &ApiDeps,
    name: &str,
    id: &str,
    body: &[u8],
) -> Result<ApiResponse, ApiResponse> {
    enabled(home, name)?;
    let id = job_id(id)?;
    // No body at all means the defaults.
    let b: CancelBody = if body.is_empty() {
        CancelBody::default()
    } else {
        parse(body)?
    };
    let reason = b.reason.unwrap_or_else(|| DEFAULT_REASON.to_string());
    one_line(&reason, "reason")?;
    let mut args = vec!["cancel".to_string(), format!("--reason={reason}")];
    if b.force.unwrap_or(false) {
        args.push("--force".to_string());
    }
    if b.only.unwrap_or(false) {
        args.push("--only".to_string());
    }
    args.extend(["--".to_string(), id]);
    let out = finished(deps.cli.run(name, &args), true)?;
    Ok(ApiResponse::ok(json!({"output": out.stdout})))
}

#[cfg(test)]
mod tests {
    use crate::api::http::{route, ApiResponse};
    use crate::api::testutil::*;
    use crate::request::Action;
    use serde_json::json;
    use std::sync::Arc;

    struct Fx {
        _t: tempfile::TempDir,
        home: factory_core::Home,
        cli: Arc<FakeCli>,
        spec: std::path::PathBuf,
        plans: std::path::PathBuf,
    }

    fn fx() -> Fx {
        let (t, home) = fixture();
        let plans = t.path().join("work").join("plans");
        std::fs::create_dir_all(&plans).expect("plans");
        let spec = t.path().join("work").join("My Spec.md");
        std::fs::write(&spec, "# spec").expect("spec");
        Fx {
            _t: t,
            home,
            cli: Arc::new(FakeCli::default()),
            spec,
            plans,
        }
    }

    fn post(f: &Fx, path: &str, body: &[u8]) -> ApiResponse {
        route(
            &f.home,
            &deps_with(f.cli.clone()),
            "POST",
            path,
            "",
            &headers(Some(TOKEN), "localhost:1"),
            body,
        )
    }

    fn create_body(f: &Fx) -> serde_json::Value {
        json!({"spec": f.spec, "plans": f.plans})
    }

    fn code(r: &ApiResponse) -> (u16, String) {
        (
            r.status,
            r.body["error"]["code"].as_str().unwrap_or("").to_string(),
        )
    }

    fn queued(f: &Fx) -> usize {
        crate::queue::list(&f.home).len()
    }

    #[test]
    fn create_runs_new_once_with_canonical_paths_then_queues_a_run() {
        let f = fx();
        f.cli
            .reply_stdout("created job 007 in 2026-10-17-007-work\n");
        let r = post(
            &f,
            "/projects/good/jobs",
            create_body(&f).to_string().as_bytes(),
        );
        assert_eq!(r.status, 201, "{}", r.body);
        assert_eq!(r.body["job"], "007");
        let calls = f.cli.calls();
        assert_eq!(calls.len(), 1);
        let canon = |p: &std::path::Path| {
            std::fs::canonicalize(p)
                .expect("canon")
                .display()
                .to_string()
        };
        assert_eq!(calls[0].0, "good");
        assert_eq!(
            calls[0].1,
            vec![
                "new".to_string(),
                format!("--plans={}", canon(&f.plans)),
                format!("--spec={}", canon(&f.spec)),
                "--".to_string(),
                "plans".to_string(),
                "plans".to_string()
            ]
        );
        let items = crate::queue::list(&f.home);
        assert_eq!(items.len(), 1);
        match &items[0] {
            crate::QueueItem::Ok(req) => {
                assert_eq!(
                    (req.action, req.job.as_str(), req.project.as_str()),
                    (Action::Run, "007", "good")
                );
                assert!(req.series, "series defaults to true");
                assert_eq!(r.body["requestId"], req.id.as_str());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn create_passes_model_and_feature_and_run_false_queues_nothing() {
        let f = fx();
        f.cli.reply_stdout("created job 001 in x\n");
        let mut body = create_body(&f);
        body["model"] = json!("claude-opus-4.1_x");
        body["feature"] = json!("--evil feature");
        body["run"] = json!(false);
        let r = post(&f, "/projects/good/jobs", body.to_string().as_bytes());
        assert_eq!(r.status, 201, "{}", r.body);
        assert!(r.body["requestId"].is_null());
        assert_eq!(queued(&f), 0);
        let args = &f.cli.calls()[0].1;
        assert!(args.contains(&"--model=claude-opus-4.1_x".to_string()));
        assert_eq!(args[args.len() - 1], "--evil feature");
        assert_eq!(args[args.len() - 3], "--");
    }

    #[test]
    fn a_failing_new_returns_failed_with_the_stderr_tail_and_queues_nothing() {
        let f = fx();
        f.cli
            .reply(1, "", "factory: the plans folder has no spec.md\n");
        let r = post(
            &f,
            "/projects/good/jobs",
            create_body(&f).to_string().as_bytes(),
        );
        assert_eq!(code(&r), (500, "failed".to_string()));
        assert!(r.body["error"]["message"]
            .as_str()
            .expect("msg")
            .contains("no spec.md"));
        assert_eq!(f.cli.calls().len(), 1);
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn create_refusals_run_nothing_and_queue_nothing() {
        let f = fx();
        let dir = f._t.path().join("work");
        let file_as_plans = f.spec.clone();
        let cases: Vec<(&str, serde_json::Value)> = vec![
            (
                "relative spec",
                json!({"spec": "rel/spec.md", "plans": f.plans}),
            ),
            (
                "missing spec",
                json!({"spec": dir.join("none.md"), "plans": f.plans}),
            ),
            (
                "plans is a file",
                json!({"spec": f.spec, "plans": file_as_plans}),
            ),
            (
                "dotdot",
                json!({"spec": format!("{}/plans/../My Spec.md", dir.display()), "plans": f.plans}),
            ),
            (
                "extra field",
                json!({"spec": f.spec, "plans": f.plans, "cmd": "x"}),
            ),
            (
                "bad model",
                json!({"spec": f.spec, "plans": f.plans, "model": "a b"}),
            ),
            (
                "empty model",
                json!({"spec": f.spec, "plans": f.plans, "model": ""}),
            ),
            (
                "long model",
                json!({"spec": f.spec, "plans": f.plans, "model": "m".repeat(65)}),
            ),
            (
                "multiline feature",
                json!({"spec": f.spec, "plans": f.plans, "feature": "a\nb"}),
            ),
            (
                "run is a string",
                json!({"spec": f.spec, "plans": f.plans, "run": "yes"}),
            ),
        ];
        for (name, body) in cases {
            let r = post(&f, "/projects/good/jobs", body.to_string().as_bytes());
            assert_eq!(
                code(&r),
                (400, "bad_request".to_string()),
                "{name}: {}",
                r.body
            );
        }
        let huge = format!(
            r#"{{"spec":"/x","plans":"/y","feature":"{}"}}"#,
            "a".repeat(70 * 1024)
        );
        assert_eq!(
            code(&post(&f, "/projects/good/jobs", huge.as_bytes())).1,
            "bad_request"
        );
        assert_eq!(
            code(&post(&f, "/projects/good/jobs", b"{not json")).1,
            "bad_request"
        );
        assert_eq!(code(&post(&f, "/projects/good/jobs", b"")).1, "bad_request");
        let r = post(
            &f,
            "/projects/broken/jobs",
            create_body(&f).to_string().as_bytes(),
        );
        assert_eq!(code(&r), (409, "project_disabled".to_string()));
        assert_eq!(
            code(&post(&f, "/projects/ghost/jobs", b"{}")),
            (404, "not_found".to_string())
        );
        assert_eq!(
            code(&post(&f, "/projects/Bad..Name/jobs", b"{}")).1,
            "bad_request"
        );
        assert!(f.cli.calls().is_empty());
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn series_is_optional_boolean_and_slug_is_derived_or_given() {
        let f = fx();
        f.cli.reply_stdout("created job 001 in x\n");
        let mut body = create_body(&f);
        body["series"] = json!(false);
        assert_eq!(
            post(&f, "/projects/good/jobs", body.to_string().as_bytes()).status,
            201
        );
        match &crate::queue::list(&f.home)[0] {
            crate::QueueItem::Ok(req) => assert!(!req.series),
            other => panic!("{other:?}"),
        }
        let n = f.cli.calls().len();
        for bad in [json!("yes"), json!(1)] {
            let mut b = create_body(&f);
            b["series"] = bad;
            let r = post(&f, "/projects/good/jobs", b.to_string().as_bytes());
            assert_eq!(code(&r), (400, "bad_request".to_string()));
        }
        assert_eq!(f.cli.calls().len(), n);

        // Derivation from a dated plans folder, and the override.
        let dated = f._t.path().join("2026-10-16-Standalone Software_Factory");
        std::fs::create_dir_all(&dated).expect("dated");
        let b = json!({"spec": f.spec, "plans": dated, "run": false});
        assert_eq!(
            post(&f, "/projects/good/jobs", b.to_string().as_bytes()).status,
            201
        );
        let args = &f.cli.calls()[n].1;
        assert_eq!(args[args.len() - 2], "standalone-software-factory");
        let b = json!({"spec": f.spec, "plans": dated, "run": false, "slug": "my-slug1"});
        assert_eq!(
            post(&f, "/projects/good/jobs", b.to_string().as_bytes()).status,
            201
        );
        assert_eq!(
            f.cli.calls()[n + 1].1[f.cli.calls()[n + 1].1.len() - 2],
            "my-slug1"
        );

        // Invalid slugs and an underivable name run nothing.
        let calls = f.cli.calls().len();
        for s in ["", "-a", "A", "a b", "a/b", &"a".repeat(65)] {
            let b = json!({"spec": f.spec, "plans": f.plans, "slug": s});
            assert_eq!(
                code(&post(&f, "/projects/good/jobs", b.to_string().as_bytes())).1,
                "bad_request",
                "{s:?}"
            );
        }
        let odd = f._t.path().join("2026-10-16-___");
        std::fs::create_dir_all(&odd).expect("odd");
        let b = json!({"spec": f.spec, "plans": odd});
        assert_eq!(
            code(&post(&f, "/projects/good/jobs", b.to_string().as_bytes())).1,
            "bad_request"
        );
        assert_eq!(f.cli.calls().len(), calls);
    }

    fn board_with(f: &Fx, stage: &str, cancelled: bool) {
        board_with_review(f, stage, cancelled, "pass");
    }

    fn board_with_review(f: &Fx, stage: &str, cancelled: bool, review: &str) {
        let job = job_json("001", "001-first")
            .replace(
                r#""stage":"build""#,
                &format!(r#""stage":"{stage}","cancelled":{cancelled}"#),
            )
            .replace(
                r#""reviews":{}"#,
                &format!(r#""reviews":{{"code":"{review}"}}"#),
            );
        write_board(&f.home, &format!(r#"{{"jobs":[{job}]}}"#));
    }

    #[test]
    fn approve_queues_only_for_needs_human_or_approve() {
        let f = fx();
        board_with(&f, "build", false);
        let r = post(&f, "/projects/good/jobs/1/approve", b"");
        assert_eq!(code(&r), (409, "conflict".to_string()));
        assert_eq!(queued(&f), 0);
        board_with(&f, "needs-human", true);
        assert_eq!(
            code(&post(&f, "/projects/good/jobs/1/approve", b"")),
            (409, "conflict".to_string())
        );
        board_with(&f, "needs-human", false);
        let r = post(&f, "/projects/good/jobs/1/approve", b"");
        assert_eq!(r.status, 202, "{}", r.body);
        assert_eq!(queued(&f), 1);
        match &crate::queue::list(&f.home)[0] {
            crate::QueueItem::Ok(req) => {
                assert_eq!((req.action, req.job.as_str()), (Action::Approve, "001"));
                assert_eq!(r.body["requestId"], req.id.as_str());
            }
            other => panic!("{other:?}"),
        }
        // The same second and job again is the same request id.
        assert_eq!(
            code(&post(&f, "/projects/good/jobs/001/approve", b"")),
            (409, "conflict".to_string())
        );
        board_with(&f, "approve", false);
        assert!(f.cli.calls().is_empty());
    }

    #[test]
    fn approve_of_a_needs_human_job_without_a_review_is_a_conflict_unless_told_otherwise() {
        let f = fx();
        board_with_review(&f, "needs-human", false, "pending");
        let r = post(&f, "/projects/good/jobs/1/approve", b"");
        assert_eq!(code(&r), (409, "conflict".to_string()));
        let msg = r.body["error"]["message"].as_str().expect("message");
        assert!(
            msg.starts_with("job 001 has no code review yet") && msg.contains("--without-review"),
            "{msg}"
        );
        assert_eq!(queued(&f), 0);
        let r = post(
            &f,
            "/projects/good/jobs/1/approve",
            br#"{"without_review":false}"#,
        );
        assert_eq!(code(&r).0, 409);
        assert_eq!(
            code(&post(
                &f,
                "/projects/good/jobs/1/approve",
                br#"{"nope":true}"#
            ))
            .1,
            "bad_request"
        );
        let r = post(
            &f,
            "/projects/good/jobs/1/approve",
            br#"{"without_review":true}"#,
        );
        assert_eq!(r.status, 202, "{}", r.body);
        match &crate::queue::list(&f.home)[0] {
            crate::QueueItem::Ok(req) => assert!(req.without_review),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn approve_of_a_job_in_stage_approve_or_with_a_pass_does_not_need_the_flag() {
        let f = fx();
        board_with_review(&f, "approve", false, "pending");
        assert_eq!(post(&f, "/projects/good/jobs/1/approve", b"").status, 202);
        let f = fx();
        board_with_review(&f, "needs-human", false, "pass");
        assert_eq!(post(&f, "/projects/good/jobs/1/approve", b"").status, 202);
        match &crate::queue::list(&f.home)[0] {
            crate::QueueItem::Ok(req) => assert!(!req.without_review),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn approve_with_open_changes_needs_a_waive_reason() {
        let f = fx();
        open_changes_board(&f);
        for body in [&b"{}"[..], br#"{"without_review":true}"#] {
            let r = post(&f, "/projects/good/jobs/1/approve", body);
            assert_eq!(code(&r), (409, "conflict".to_string()));
        }
        assert_eq!(queued(&f), 0);
        let r = post(
            &f,
            "/projects/good/jobs/1/approve",
            br#"{"waive_reason":"a\nb"}"#,
        );
        assert_eq!(code(&r).0, 400);
        assert_eq!(queued(&f), 0);
        let r = post(
            &f,
            "/projects/good/jobs/1/approve",
            br#"{"waive_reason":"known flake"}"#,
        );
        assert_eq!(r.status, 202, "{}", r.body);
        match &crate::queue::list(&f.home)[0] {
            crate::QueueItem::Ok(req) => {
                assert_eq!(req.waive_reason.as_deref(), Some("known flake"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn approve_of_a_job_in_stage_approve_with_open_changes_is_a_conflict() {
        let f = fx();
        let job = job_json("001", "001-first").replace(
            r#""stage":"build""#,
            r#""stage":"approve","last_review":{"round":1,"verdict":"changes","blockers":1,"file":"review-1.md","source":"build"}"#,
        );
        write_board(&f.home, &format!(r#"{{"jobs":[{job}]}}"#));
        let r = post(&f, "/projects/good/jobs/1/approve", b"");
        assert_eq!(code(&r), (409, "conflict".to_string()), "{}", r.body);
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn approve_checks_the_job_id() {
        let f = fx();
        board_with(&f, "approve", false);
        assert_eq!(
            code(&post(&f, "/projects/good/jobs/9/approve", b"")),
            (404, "not_found".to_string())
        );
        for id in ["1%2F2", "1x", "1234567", "-1", "0", "000"] {
            assert_eq!(
                code(&post(&f, &format!("/projects/good/jobs/{id}/approve"), b"")).1,
                "bad_request",
                "{id}"
            );
        }
        // A slash makes another path, which does not exist.
        assert_eq!(
            code(&post(&f, "/projects/good/jobs/1/2/approve", b"")).1,
            "not_found"
        );
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn create_refusal_is_a_conflict() {
        let f = fx();
        let text = format!(
            "factory: the spec has no user decision. {}",
            factory_engine::SPEC_OVERRIDE_HINT
        );
        f.cli.reply(1, "", &text);
        let r = post(
            &f,
            "/projects/good/jobs",
            create_body(&f).to_string().as_bytes(),
        );
        assert_eq!(code(&r), (409, "conflict".to_string()), "{}", r.body);
        let msg = r.body["error"]["message"].as_str().unwrap_or("");
        assert!(msg.contains("--accept-spec"), "{msg}");
        assert_eq!(f.cli.calls().len(), 1);
        assert_eq!(queued(&f), 0);
    }

    fn open_changes_board(f: &Fx) {
        // A changes verdict always leaves the code role at changes, so a waiver is allowed.
        let job = job_json("001", "001-first")
            .replace(
                r#""stage":"build""#,
                r#""stage":"needs-human","last_review":{"round":2,"verdict":"changes","blockers":2,"file":"review-2.md","source":"review"}"#,
            )
            .replace(r#""reviews":{}"#, r#""reviews":{"code":"changes"}"#);
        write_board(&f.home, &format!(r#"{{"jobs":[{job}]}}"#));
    }

    #[test]
    fn waive_with_without_review_is_a_bad_request() {
        let f = fx();
        open_changes_board(&f);
        let r = post(
            &f,
            "/projects/good/jobs/1/approve",
            br#"{"waive_reason":"x","without_review":true}"#,
        );
        assert_eq!(code(&r), (400, "bad_request".to_string()), "{}", r.body);
        assert_eq!(queued(&f), 0);
    }

    const CHECKS_FAILED: &str = r#""park_resume":"merge","park_kind":"checks-failed""#;

    #[test]
    fn override_reason_is_checked_by_the_api() {
        let f = fx();
        parked(&f, "needs-human", CHECKS_FAILED);
        let approve = |body: &[u8]| post(&f, "/projects/good/jobs/1/approve", body);
        for body in [
            &br#"{"override_reason":"a\nb"}"#[..],
            br#"{"override_reason":"","without_review":false}"#,
            br#"{"override_reason":"x","without_review":true}"#,
        ] {
            let r = approve(body);
            assert_eq!(code(&r), (400, "bad_request".to_string()), "{}", r.body);
        }
        assert_eq!(queued(&f), 0);
        let r = approve(b"{}");
        assert_eq!(code(&r), (409, "conflict".to_string()), "{}", r.body);
        let msg = r.body["error"]["message"].as_str().expect("message");
        assert!(msg.contains("--override"), "{msg}");
        let r = approve(br#"{"override_reason":"flaky test"}"#);
        assert_eq!(r.status, 202, "{}", r.body);
        match &crate::queue::list(&f.home)[0] {
            crate::QueueItem::Ok(req) => {
                assert_eq!(req.override_reason.as_deref(), Some("flaky test"));
            }
            other => panic!("{other:?}"),
        }
    }

    fn stored_request(f: &Fx) -> crate::Request {
        match &crate::queue::list(&f.home)[0] {
            crate::QueueItem::Ok(req) => req.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_outdated_head_is_a_conflict() {
        let f = fx();
        parked(
            &f,
            "needs-human",
            &format!(r#""head":"{}""#, "b".repeat(40)),
        );
        let body = json!({"head": "a".repeat(40), "without_review": true}).to_string();
        let r = post(&f, "/projects/good/jobs/1/approve", body.as_bytes());
        assert_eq!(code(&r), (409, "conflict".to_string()), "{}", r.body);
        let msg = r.body["error"]["message"].as_str().expect("message");
        assert!(msg.contains("moved from"), "{msg}");
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn a_head_for_a_job_without_one_is_a_conflict() {
        let f = fx();
        parked(&f, "needs-human", r#""cancelled":false"#);
        let body = json!({"head": "a".repeat(40), "without_review": true}).to_string();
        let r = post(&f, "/projects/good/jobs/1/approve", body.as_bytes());
        assert_eq!(code(&r), (409, "conflict".to_string()), "{}", r.body);
        let msg = r.body["error"]["message"].as_str().expect("message");
        assert!(msg.contains("has no commit"), "{msg}");
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn a_bad_head_is_a_bad_request() {
        let f = fx();
        parked(
            &f,
            "needs-human",
            &format!(r#""head":"{}""#, "b".repeat(40)),
        );
        let r = post(&f, "/projects/good/jobs/1/approve", br#"{"head":"abc"}"#);
        assert_eq!(code(&r), (400, "bad_request".to_string()), "{}", r.body);
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn a_head_goes_with_a_reason() {
        let f = fx();
        let sha = "c".repeat(40);
        parked(
            &f,
            "needs-human",
            &format!(r#"{CHECKS_FAILED},"head":"{sha}""#),
        );
        let body = json!({"head": sha, "override_reason": "x"}).to_string();
        let r = post(&f, "/projects/good/jobs/1/approve", body.as_bytes());
        assert_eq!(r.status, 202, "{}", r.body);
        let req = stored_request(&f);
        assert_eq!(req.head.as_deref(), Some(sha.as_str()));
        assert_eq!(req.override_reason.as_deref(), Some("x"));
    }

    #[test]
    fn a_failed_setup_or_a_tampered_builder_is_never_queued_for_approve() {
        for kind in ["setup-failed", "builder-tampered"] {
            let f = fx();
            parked(&f, "needs-human", &format!(r#""park_kind":"{kind}""#));
            for body in [
                &b"{}"[..],
                br#"{"without_review":true}"#,
                br#"{"waive_reason":"x"}"#,
                br#"{"override_reason":"x"}"#,
            ] {
                let r = post(&f, "/projects/good/jobs/1/approve", body);
                assert_eq!(code(&r), (409, "conflict".to_string()), "{kind} {}", r.body);
            }
            assert_eq!(queued(&f), 0, "{kind}");
        }
    }

    #[test]
    fn a_second_override_request_is_refused() {
        let f = fx();
        parked(&f, "needs-human", CHECKS_FAILED);
        let body = br#"{"override_reason":"flaky test"}"#;
        assert_eq!(post(&f, "/projects/good/jobs/1/approve", body).status, 202);
        let r = post(&f, "/projects/good/jobs/1/approve", body);
        assert_eq!(code(&r), (409, "conflict".to_string()), "{}", r.body);
        assert_eq!(queued(&f), 1);
    }

    #[test]
    fn waive_with_a_failed_security_review_is_a_conflict() {
        let f = fx();
        let job = job_json("001", "001-first")
            .replace(
                r#""stage":"build""#,
                r#""stage":"needs-human","last_review":{"round":2,"verdict":"changes","blockers":2,"file":"review-2.md","source":"review"}"#,
            )
            .replace(
                r#""reviews":{}"#,
                r#""reviews":{"code":"changes","security":"failed"}"#,
            );
        write_board(&f.home, &format!(r#"{{"jobs":[{job}]}}"#));
        let r = post(
            &f,
            "/projects/good/jobs/1/approve",
            br#"{"waive_reason":"known flake"}"#,
        );
        assert_eq!(code(&r), (409, "conflict".to_string()), "{}", r.body);
        let msg = r.body["error"]["message"].as_str().unwrap_or("");
        assert!(msg.contains("no security review yet"), "{msg}");
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn waive_without_open_changes_is_a_conflict() {
        let f = fx();
        board_with(&f, "needs-human", false);
        let r = post(
            &f,
            "/projects/good/jobs/1/approve",
            br#"{"waive_reason":"known flake"}"#,
        );
        assert_eq!(code(&r), (409, "conflict".to_string()), "{}", r.body);
        let msg = r.body["error"]["message"].as_str().unwrap_or("");
        assert!(
            msg.contains("has no open review findings to waive"),
            "{msg}"
        );
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn waive_reason_length_is_checked() {
        let f = fx();
        open_changes_board(&f);
        let body = |reason: &str| json!({"waive_reason": reason}).to_string();
        let r = post(
            &f,
            "/projects/good/jobs/1/approve",
            body(&"x".repeat(201)).as_bytes(),
        );
        assert_eq!(code(&r), (400, "bad_request".to_string()), "{}", r.body);
        assert_eq!(
            r.body["error"]["message"].as_str(),
            Some("the waive reason is longer than 200 characters")
        );
        for blank in ["\r", "   "] {
            let r = post(&f, "/projects/good/jobs/1/approve", body(blank).as_bytes());
            assert_eq!(code(&r), (400, "bad_request".to_string()), "{blank:?}");
            assert_eq!(
                r.body["error"]["message"].as_str(),
                Some("the waive reason is empty"),
                "{blank:?}"
            );
        }
        assert_eq!(queued(&f), 0);
        let r = post(
            &f,
            "/projects/good/jobs/1/approve",
            body(&"x".repeat(200)).as_bytes(),
        );
        assert_eq!(r.status, 202, "{}", r.body);
        assert_eq!(queued(&f), 1);
    }

    #[test]
    fn create_refusal_on_stdout_is_a_conflict() {
        let f = fx();
        let text = format!(
            "factory: the spec has no user decision. {}\n",
            factory_engine::SPEC_OVERRIDE_HINT
        );
        f.cli.reply(1, &text, "");
        let r = post(
            &f,
            "/projects/good/jobs",
            create_body(&f).to_string().as_bytes(),
        );
        assert_eq!(code(&r), (409, "conflict".to_string()), "{}", r.body);
        assert_eq!(f.cli.calls().len(), 1);
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn create_other_failures_stay_failures() {
        let f = fx();
        f.cli.reply(1, "", "factory: plan file not found");
        let r = post(
            &f,
            "/projects/good/jobs",
            create_body(&f).to_string().as_bytes(),
        );
        assert_eq!(code(&r), (500, "failed".to_string()), "{}", r.body);
    }

    #[test]
    fn create_waits_for_the_spec_review_longer_than_other_commands() {
        let f = fx();
        f.cli.reply_stdout("created job 001 in x\n");
        let mut body = create_body(&f);
        body["run"] = json!(false);
        let r = post(&f, "/projects/good/jobs", body.to_string().as_bytes());
        assert_eq!(r.status, 201, "{}", r.body);
        // The default stall_minutes is 10, and the create call gets two minutes more.
        assert_eq!(
            f.cli.timeouts(),
            vec![Some(std::time::Duration::from_secs(12 * 60))]
        );
    }

    #[test]
    fn create_timeout_follows_the_project_stall_minutes() {
        let f = fx();
        // The settings resolve only with the preset in place, else they fail closed to the default.
        factory_core::preset::seed(&f.home.presets_dir()).expect("presets");
        // The base branch needs a commit, so its tip files can be read.
        let repo = git2::Repository::open(f._t.path().join("repo")).expect("repo");
        let sig = git2::Signature::now("t", "t@example.com").expect("sig");
        let tree = repo
            .find_tree(repo.index().expect("index").write_tree().expect("tree"))
            .expect("tree");
        repo.commit(Some("refs/heads/trunk"), &sig, &sig, "init", &tree, &[])
            .expect("commit");
        let file = f.home.project_dir("good").join("project.toml");
        let text = std::fs::read_to_string(&file).expect("project.toml");
        std::fs::write(&file, format!("{text}stall_minutes = 3\n")).expect("write");
        f.cli.reply_stdout("created job 001 in x\n");
        let mut body = create_body(&f);
        body["run"] = json!(false);
        let r = post(&f, "/projects/good/jobs", body.to_string().as_bytes());
        assert_eq!(r.status, 201, "{}", r.body);
        assert_eq!(
            f.cli.timeouts(),
            vec![Some(std::time::Duration::from_secs(5 * 60))]
        );
    }

    #[test]
    fn create_passes_accept_spec_joined_to_its_flag() {
        let f = fx();
        f.cli.reply_stdout("created job 001 in x\n");
        let mut body = create_body(&f);
        body["run"] = json!(false);
        body["accept_spec"] = json!("--checked by hand");
        let r = post(&f, "/projects/good/jobs", body.to_string().as_bytes());
        assert_eq!(r.status, 201, "{}", r.body);
        let args = &f.cli.calls()[0].1;
        let at = args
            .iter()
            .position(|a| a == "--accept-spec=--checked by hand")
            .expect("accept-spec arg");
        let dashes = args.iter().position(|a| a == "--").expect("--");
        assert!(at < dashes, "{args:?}");
    }

    #[test]
    fn create_passes_one_job_and_accept_over_budget_before_the_separator() {
        let f = fx();
        f.cli
            .reply_stdout("created job 007 in 2026-10-17-007-work\n");
        let mut body = create_body(&f);
        body["one_job"] = json!(true);
        body["accept_over_budget"] = json!(true);
        let r = post(&f, "/projects/good/jobs", body.to_string().as_bytes());
        assert_eq!(r.status, 201, "{}", r.body);
        let args = &f.cli.calls()[0].1;
        let sep = args.iter().position(|a| a == "--").expect("separator");
        let one = args.iter().position(|a| a == "--one-job").expect("one-job");
        let over = args
            .iter()
            .position(|a| a == "--accept-over-budget")
            .expect("over");
        assert!(one < sep && over < sep, "{args:?}");
    }

    #[test]
    fn create_refuses_accept_over_budget_without_one_job() {
        let f = fx();
        for one_job in [None, Some(false)] {
            let mut body = create_body(&f);
            body["accept_over_budget"] = json!(true);
            if let Some(v) = one_job {
                body["one_job"] = json!(v);
            }
            let r = post(&f, "/projects/good/jobs", body.to_string().as_bytes());
            assert_eq!(code(&r), (400, "bad_request".to_string()), "{one_job:?}");
            let message = r.body["error"]["message"].as_str().unwrap_or("");
            assert!(
                message.contains("accept_over_budget needs one_job"),
                "{message}"
            );
        }
        assert!(f.cli.calls().is_empty());
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn create_answers_needs_consent_with_a_conflict() {
        let f = fx();
        let refusal = "needs consent: this job is estimated at 2 weighted tokens and the budget is 1; raise budget_weighted in project.toml or pass --accept-over-budget\n";
        for stderr in [refusal.to_string(), format!("note: x\n{refusal}")] {
            f.cli.reply(1, "", &stderr);
            let mut body = create_body(&f);
            body["one_job"] = json!(true);
            let r = post(&f, "/projects/good/jobs", body.to_string().as_bytes());
            assert_eq!(code(&r), (409, "conflict".to_string()), "{}", r.body);
            let message = r.body["error"]["message"].as_str().unwrap_or("");
            assert!(message.contains("--accept-over-budget"), "{message}");
        }
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn create_refuses_a_bad_accept_spec_reason() {
        let f = fx();
        for reason in ["a\nb".to_string(), "".to_string(), "x".repeat(201)] {
            let mut body = create_body(&f);
            body["accept_spec"] = json!(reason);
            let r = post(&f, "/projects/good/jobs", body.to_string().as_bytes());
            assert_eq!(code(&r), (400, "bad_request".to_string()), "{reason:?}");
        }
        assert!(f.cli.calls().is_empty());
    }

    #[test]
    fn rework_sends_the_note_as_one_argument() {
        let f = fx();
        f.cli
            .reply_stdout("job 001 back to build, round reset to 0\n");
        let note = "fix it; rm -rf / $(x) --force";
        let r = post(
            &f,
            "/projects/good/jobs/1/rework",
            json!({"note": note}).to_string().as_bytes(),
        );
        assert_eq!(r.status, 200, "{}", r.body);
        assert_eq!(
            r.body["output"],
            "job 001 back to build, round reset to 0\n"
        );
        let calls = f.cli.calls();
        assert_eq!(
            calls[0].1,
            vec![
                "rework".to_string(),
                "--".to_string(),
                "001".to_string(),
                note.to_string()
            ]
        );
        // Only the create call has its own time limit.
        assert_eq!(f.cli.timeouts(), vec![None]);
    }

    #[test]
    fn forced_rework_passes_force_before_the_separator() {
        let f = fx();
        let r = post(
            &f,
            "/projects/good/jobs/1/rework",
            br#"{"note":"n","force":true}"#,
        );
        assert_eq!(r.status, 200, "{}", r.body);
        assert_eq!(
            f.cli.calls()[0].1,
            ["rework", "--force", "--", "001", "n"].map(String::from)
        );
    }

    #[test]
    fn unforced_rework_args_are_unchanged() {
        let f = fx();
        let r = post(&f, "/projects/good/jobs/1/rework", br#"{"note":"n"}"#);
        assert_eq!(r.status, 200);
        assert_eq!(
            f.cli.calls()[0].1,
            ["rework", "--", "001", "n"].map(String::from)
        );
    }

    #[test]
    fn rework_with_force_false_is_unforced() {
        let f = fx();
        let r = post(
            &f,
            "/projects/good/jobs/1/rework",
            br#"{"note":"n","force":false}"#,
        );
        assert_eq!(r.status, 200, "{}", r.body);
        assert_eq!(
            f.cli.calls()[0].1,
            ["rework", "--", "001", "n"].map(String::from)
        );
    }

    #[test]
    fn forced_rework_keeps_the_note_after_the_separator() {
        let f = fx();
        let r = post(
            &f,
            "/projects/good/jobs/1/rework",
            br#"{"note":"-x","force":true}"#,
        );
        assert_eq!(r.status, 200, "{}", r.body);
        assert_eq!(
            f.cli.calls()[0].1,
            ["rework", "--force", "--", "001", "-x"].map(String::from)
        );
    }

    #[test]
    fn a_non_boolean_force_is_400() {
        let f = fx();
        let r = post(
            &f,
            "/projects/good/jobs/1/rework",
            br#"{"note":"n","force":"yes"}"#,
        );
        assert_eq!(code(&r), (400, "bad_request".to_string()));
        assert!(f.cli.calls().is_empty());
    }

    /// A parked job on the board. `extra` is added after the stage, `stage` replaces `build`.
    fn parked(f: &Fx, stage: &str, extra: &str) {
        let job = job_json("001", "001-first").replace(
            r#""stage":"build""#,
            &format!(r#""stage":"{stage}",{extra}"#),
        );
        write_board(&f.home, &format!(r#"{{"jobs":[{job}]}}"#));
    }

    const RESUME_MERGE: &str = r#""park_resume":"merge","park_kind":"other","stage_history":[{"stage":"approve","at":1.0},{"stage":"needs-human","at":2.0}]"#;

    #[test]
    fn retry_queues_a_request() {
        let f = fx();
        parked(&f, "needs-human", RESUME_MERGE);
        let r = post(&f, "/projects/good/jobs/1/retry", b"");
        assert_eq!(r.status, 202, "{}", r.body);
        assert_eq!(queued(&f), 1);
        match &crate::queue::list(&f.home)[0] {
            crate::QueueItem::Ok(req) => {
                assert_eq!((req.action, req.job.as_str()), (Action::Retry, "001"));
                assert!(!req.series && !req.without_review && req.waive_reason.is_none());
                assert_eq!(r.body["requestId"], req.id.as_str());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn retry_without_resume_is_409_and_queues_nothing() {
        let f = fx();
        parked(&f, "needs-human", r#""park_kind":"other""#);
        let r = post(&f, "/projects/good/jobs/1/retry", b"");
        assert_eq!(code(&r), (409, "conflict".to_string()));
        assert_eq!(
            r.body["error"]["message"],
            "job 001 has no stage to retry at; use factory rework 001 <note>, factory cancel 001, factory approve 001 --without-review (the review has not run)"
        );
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn retry_of_a_cancelled_job_is_409() {
        let f = fx();
        parked(
            &f,
            "needs-human",
            &format!(r#""cancelled":true,{RESUME_MERGE}"#),
        );
        let r = post(&f, "/projects/good/jobs/1/retry", b"");
        assert_eq!(code(&r), (409, "conflict".to_string()));
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn retry_outside_needs_human_is_409() {
        let f = fx();
        parked(&f, "build", RESUME_MERGE);
        let r = post(&f, "/projects/good/jobs/1/retry", b"");
        assert_eq!(code(&r), (409, "conflict".to_string()));
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn retry_of_an_unknown_job_is_404() {
        let f = fx();
        parked(&f, "needs-human", RESUME_MERGE);
        let r = post(&f, "/projects/good/jobs/9/retry", b"");
        assert_eq!(code(&r), (404, "not_found".to_string()));
    }

    #[test]
    fn retry_refuses_unknown_body_fields() {
        let f = fx();
        parked(&f, "needs-human", RESUME_MERGE);
        let r = post(&f, "/projects/good/jobs/1/retry", br#"{"x":1}"#);
        assert_eq!(code(&r), (400, "bad_request".to_string()));
        assert_eq!(queued(&f), 0);
        assert_eq!(post(&f, "/projects/good/jobs/1/retry", b"{}").status, 202);
    }

    #[test]
    fn retry_with_a_pending_batch_commit_is_409() {
        let f = fx();
        let snap = r#","batch_snapshot":"abc123""#;
        parked(&f, "needs-human", &format!("{RESUME_MERGE}{snap}"));
        let r = post(&f, "/projects/good/jobs/1/retry", b"");
        assert_eq!(code(&r), (409, "conflict".to_string()), "{}", r.body);
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn a_merge_retry_without_an_earlier_approval_and_open_changes_is_409() {
        let f = fx();
        let review = r#""last_review":{"round":1,"verdict":"changes","blockers":1,"file":"review-code-r1.md","source":"review"}"#;
        parked(
            &f,
            "needs-human",
            &format!(r#""park_resume":"merge","park_kind":"other",{review}"#),
        );
        let r = post(&f, "/projects/good/jobs/1/retry", b"");
        assert_eq!(code(&r), (409, "conflict".to_string()), "{}", r.body);
        assert_eq!(queued(&f), 0);
    }

    #[test]
    fn a_second_retry_while_an_approve_is_queued_is_409() {
        let f = fx();
        parked(&f, "needs-human", RESUME_MERGE);
        let first = crate::Request::new("good", Action::Approve, "001", false, 1).expect("req");
        crate::queue::enqueue(&f.home, &first).expect("enqueue");
        let r = post(&f, "/projects/good/jobs/1/retry", b"");
        assert_eq!(code(&r), (409, "conflict".to_string()));
        assert_eq!(queued(&f), 1);
    }

    #[test]
    fn a_second_retry_while_a_retry_is_queued_is_409() {
        let f = fx();
        parked(&f, "needs-human", RESUME_MERGE);
        let first = crate::Request::new("good", Action::Retry, "001", false, 1).expect("req");
        crate::queue::enqueue(&f.home, &first).expect("enqueue");
        let r = post(&f, "/projects/good/jobs/1/retry", b"");
        assert_eq!(code(&r), (409, "conflict".to_string()));
        assert_eq!(queued(&f), 1);
    }

    #[test]
    fn an_approve_while_a_retry_is_queued_is_409() {
        let f = fx();
        parked(&f, "needs-human", RESUME_MERGE);
        let first = crate::Request::new("good", Action::Retry, "001", false, 1).expect("req");
        crate::queue::enqueue(&f.home, &first).expect("enqueue");
        let r = post(
            &f,
            "/projects/good/jobs/1/approve",
            br#"{"without_review":true}"#,
        );
        assert_eq!(code(&r), (409, "conflict".to_string()), "{}", r.body);
        assert_eq!(queued(&f), 1);
    }

    #[test]
    fn retry_route_never_calls_cancel() {
        let f = fx();
        parked(&f, "needs-human", RESUME_MERGE);
        post(&f, "/projects/good/jobs/1/retry", b"");
        assert!(f
            .cli
            .calls()
            .iter()
            .all(|c| c.1.first().map(String::as_str) != Some("cancel")));
        assert!(f.cli.calls().is_empty());
    }

    #[test]
    fn an_unknown_job_action_is_not_found() {
        let f = fx();
        let r = post(&f, "/projects/good/jobs/1/explode", b"");
        assert_eq!(code(&r), (404, "not_found".to_string()));
        assert!(f.cli.calls().is_empty());
    }

    #[test]
    fn rework_notes_are_one_short_line() {
        let f = fx();
        for note in ["two\nlines", "", "   ", &"x".repeat(201)] {
            let r = post(
                &f,
                "/projects/good/jobs/1/rework",
                json!({"note": note}).to_string().as_bytes(),
            );
            assert_eq!(code(&r), (400, "bad_request".to_string()), "{note:?}");
        }
        let r = post(
            &f,
            "/projects/good/jobs/1/rework",
            json!({"note": "x".repeat(200)}).to_string().as_bytes(),
        );
        assert_eq!(r.status, 200);
        assert_eq!(
            code(&post(&f, "/projects/good/jobs/1/rework", b"{}")).1,
            "bad_request"
        );
        assert_eq!(f.cli.calls().len(), 1);
    }

    #[test]
    fn cancel_body_only_adds_the_flag() {
        let f = fx();
        f.cli.reply_stdout("job 001 cancelled\n");
        let r = post(&f, "/projects/good/jobs/1/cancel", br#"{"only":true}"#);
        assert_eq!(r.status, 200);
        assert_eq!(
            f.cli.calls()[0].1,
            vec![
                "cancel".to_string(),
                "--reason=cancelled by user".to_string(),
                "--only".to_string(),
                "--".to_string(),
                "001".to_string()
            ]
        );
        let r = post(&f, "/projects/good/jobs/1/cancel", br#"{"only":"yes"}"#);
        assert_eq!(code(&r), (400, "bad_request".to_string()));
    }

    #[test]
    fn cancel_checks_force_and_surfaces_a_cli_refusal_as_conflict() {
        let f = fx();
        let r = post(&f, "/projects/good/jobs/1/cancel", br#"{"force":"yes"}"#);
        assert_eq!(code(&r), (400, "bad_request".to_string()));
        let r = post(&f, "/projects/good/jobs/1/cancel", br#"{"reason":"a\nb"}"#);
        assert_eq!(code(&r), (400, "bad_request".to_string()));
        assert!(f.cli.calls().is_empty());
        f.cli.reply(
            1,
            "",
            "factory: job has a live lease, use --force to cancel anyway\n",
        );
        let r = post(
            &f,
            "/projects/good/jobs/1/cancel",
            br#"{"reason":"stuck","force":false}"#,
        );
        assert_eq!(code(&r), (409, "conflict".to_string()));
        assert!(r.body["error"]["message"]
            .as_str()
            .expect("msg")
            .contains("live lease"));
        assert_eq!(
            f.cli.calls()[0].1,
            vec![
                "cancel".to_string(),
                "--reason=stuck".to_string(),
                "--".to_string(),
                "001".to_string()
            ]
        );
        f.cli.reply_stdout("job 001 cancelled\n");
        let r = post(&f, "/projects/good/jobs/1/cancel", br#"{"force":true}"#);
        assert_eq!(r.status, 200);
        assert_eq!(
            f.cli.calls()[1].1,
            vec![
                "cancel".to_string(),
                "--reason=cancelled by user".to_string(),
                "--force".to_string(),
                "--".to_string(),
                "001".to_string()
            ]
        );
        // An empty body is the defaults.
        assert_eq!(post(&f, "/projects/good/jobs/1/cancel", b"").status, 200);
    }

    #[test]
    fn a_cli_that_cannot_start_is_failed_and_other_exit_codes_are_failed() {
        let f = fx();
        f.cli.reply(2, "", "factory: cannot load the project\n");
        let r = post(&f, "/projects/good/jobs/1/cancel", b"{}");
        assert_eq!(code(&r), (500, "failed".to_string()));
    }

    #[test]
    fn methods_are_checked_per_path() {
        let f = fx();
        let h = headers(Some(TOKEN), "localhost:1");
        let d = deps_with(f.cli.clone());
        for (m, p) in [
            ("GET", "/projects/good/jobs/1/approve"),
            ("PUT", "/projects/good/jobs"),
            ("DELETE", "/projects/good/jobs/1/cancel"),
        ] {
            let r = route(&f.home, &d, m, p, "", &h, b"");
            assert_eq!(code(&r), (405, "method_not_allowed".to_string()), "{m} {p}");
        }
        assert_eq!(
            code(&route(
                &f.home,
                &d,
                "POST",
                "/projects/good/jobs/1/other",
                "",
                &h,
                b""
            ))
            .1,
            "not_found"
        );
        assert_eq!(
            code(&route(&f.home, &d, "POST", "/projects", "", &h, b"")).1,
            "method_not_allowed"
        );
    }

    #[test]
    fn unauthorized_writes_run_nothing() {
        let f = fx();
        let r = route(
            &f.home,
            &deps_with(f.cli.clone()),
            "POST",
            "/projects/good/jobs",
            "",
            &headers(None, "localhost:1"),
            b"{}",
        );
        assert_eq!(code(&r).1, "unauthorized");
        assert!(f.cli.calls().is_empty());
    }
}
