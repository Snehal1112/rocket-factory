//! `factory intake`: one pass of the issue or card queue, printed as one line, and the check of
//! the Notion setup.

use std::sync::Arc;

use factory_agent::read_secret_file;
use factory_core::Config;
use factory_engine::notion::NotionClient;
use factory_engine::{
    check_setup, missing_settings, quote_untrusted, sentence_of, GithubSource, IntakeOutcome,
    IntakeReport, NotionSource,
};

use crate::commands::{CliCtx, CliError};

/// Runs one intake pass. A dry run starts no agent and changes no label or card. A failed item is
/// reported in the line and is not an error: the item is marked and the queue moves on.
pub fn run_intake_command(ctx: &CliCtx, dry_run: bool) -> Result<String, CliError> {
    if !dry_run {
        ctx.runnable()?;
    }
    let d = ctx.driver()?;
    let cfg = d.config();
    // A project with intake off needs no token.
    if !cfg.intake {
        return Ok(render_outcome(&IntakeOutcome::Off, cfg));
    }
    // A Notion project must never fall back to the GitHub queue.
    let report = if cfg.uses_notion() {
        let client =
            notion_client(ctx, cfg).map_err(|e| CliError::Refused(format!("intake: {e}")))?;
        factory_engine::run_intake(&d, &NotionSource::new(cfg, &client), dry_run)?
    } else {
        let source = GithubSource::new(cfg, d.raw_tracker());
        factory_engine::run_intake(&d, &source, dry_run)?
    };
    Ok(render_report(&report, cfg))
}

/// The skip lines, then the sentence of a failed pass, its quoted detail and the reason file, then
/// the result line. The detail is agent text, so every line of it is quoted and none can pass as a
/// result.
fn render_report(report: &IntakeReport, cfg: &Config) -> String {
    let mut out = String::new();
    for skip in &report.skipped {
        out.push_str(&skip.line());
        out.push('\n');
    }
    if let IntakeOutcome::Failed { reason, .. } = &report.outcome {
        if let Some(sentence) = sentence_of(reason) {
            out.push_str(sentence);
            out.push('\n');
        }
        if let Some(detail) = &report.detail {
            if !detail.text.is_empty() {
                out.push_str(&quote_untrusted(&detail.text));
                out.push('\n');
            }
            if let Some(file) = &detail.file {
                out.push_str(&format!("full reason: {}\n", file.display()));
            }
        }
    }
    out.push_str(&render_outcome(&report.outcome, cfg));
    out
}

/// Reports what `intake` would see in Notion. It only reads, so it also runs with intake off.
pub fn run_intake_check(ctx: &CliCtx) -> Result<String, CliError> {
    let d = ctx.driver()?;
    let cfg = d.config();
    // Broken settings load as the defaults, which would name the wrong source.
    if cfg.degraded {
        return Err(problem(&degraded_reason(ctx)));
    }
    if !cfg.uses_notion() {
        return Err(CliError::Refused(
            "intake --check needs intake_source = \"notion\"".to_string(),
        ));
    }
    // Without its token file no client can be made, so the settings are looked at first.
    let report = match missing_settings(cfg) {
        Some(report) => report,
        None => {
            let client = notion_client(ctx, cfg).map_err(|why| problem(&why))?;
            check_setup(cfg, &client)
        }
    };
    let text = report.lines.join("\n");
    if report.ok {
        Ok(text)
    } else {
        Err(CliError::Refused(text))
    }
}

/// A problem `intake --check` found before it could make its report.
fn problem(why: &str) -> CliError {
    CliError::Refused(format!("problem: {why}"))
}

/// Why the settings failed closed. A registered project has its reason already, and a repository
/// with no registration is read again for it.
fn degraded_reason(ctx: &CliCtx) -> String {
    ctx.blocked
        .clone()
        .or_else(|| {
            let error = Config::try_load(&ctx.layout.config_file).err();
            error.map(|e| e.to_string())
        })
        .unwrap_or_else(|| "the settings failed closed".to_string())
}

/// The injected client, else one with the token from `notion_token_file`. The error says why there
/// is none.
fn notion_client(ctx: &CliCtx, cfg: &Config) -> Result<Arc<NotionClient>, String> {
    if let Some(client) = &ctx.notion {
        return Ok(client.clone());
    }
    let path = cfg
        .notion_token_path()
        .ok_or_else(|| "notion_token_file is not set, or HOME is unset for its ~".to_string())?;
    let token = read_secret_file(&path, "notion_token_file").map_err(|e| e.to_string())?;
    Ok(Arc::new(NotionClient::new(token)))
}

fn render_outcome(outcome: &IntakeOutcome, cfg: &Config) -> String {
    match outcome {
        IntakeOutcome::Off => "intake is off".to_string(),
        IntakeOutcome::NoIssue if cfg.uses_notion() => "no card".to_string(),
        IntakeOutcome::NoIssue => "no issue".to_string(),
        IntakeOutcome::DryRun { item, reason } => {
            format!("would pick {}: {reason}", item.label())
        }
        IntakeOutcome::Merged { item, jobs } => {
            format!("merged {} as job {}", item.label(), jobs.join(", "))
        }
        IntakeOutcome::Failed { item, reason } => format!("failed {}: {reason}", item.label()),
    }
}
