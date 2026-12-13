//! `factory intake`: one pass of the issue or card queue, printed as one line, and the check of
//! the Notion setup.

use std::sync::Arc;

use factory_agent::read_secret_file;
use factory_core::Config;
use factory_engine::notion::NotionClient;
use factory_engine::{check_setup, missing_settings, GithubSource, IntakeOutcome, NotionSource};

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
    let outcome = if cfg.uses_notion() {
        let client = notion_client(ctx, cfg)?;
        factory_engine::run_intake(&d, &NotionSource::new(cfg, &client), dry_run)?
    } else {
        let source = GithubSource::new(cfg, d.raw_tracker());
        factory_engine::run_intake(&d, &source, dry_run)?
    };
    Ok(render_outcome(&outcome, cfg))
}

/// Reports what `intake` would see in Notion. It only reads, so it also runs with intake off.
pub fn run_intake_check(ctx: &CliCtx) -> Result<String, CliError> {
    let d = ctx.driver()?;
    let cfg = d.config();
    if !cfg.uses_notion() {
        return Err(CliError::Refused(
            "intake --check needs intake_source = \"notion\"".to_string(),
        ));
    }
    // Without its token file no client can be made, so the settings are looked at first.
    let report = match missing_settings(cfg) {
        Some(report) => report,
        None => check_setup(cfg, &*notion_client(ctx, cfg)?),
    };
    let text = report.lines.join("\n");
    if report.ok {
        Ok(text)
    } else {
        Err(CliError::Refused(text))
    }
}

/// The injected client, else one with the token from `notion_token_file`.
fn notion_client(ctx: &CliCtx, cfg: &Config) -> Result<Arc<NotionClient>, CliError> {
    if let Some(client) = &ctx.notion {
        return Ok(client.clone());
    }
    let path = cfg.notion_token_path().ok_or_else(|| {
        CliError::Refused(
            "intake: notion_token_file is not set, or HOME is unset for its ~".to_string(),
        )
    })?;
    let token = read_secret_file(&path, "notion_token_file")
        .map_err(|e| CliError::Refused(format!("intake: {e}")))?;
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
