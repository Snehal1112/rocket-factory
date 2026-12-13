//! `factory intake`: one pass of the issue queue, printed as one line.

use factory_engine::{GithubSource, IntakeOutcome};

use crate::commands::{CliCtx, CliError};

/// Runs one intake pass. A dry run starts no agent and changes no label. A failed issue is
/// reported in the line and is not an error: the issue is labelled and the queue moves on.
pub fn run_intake_command(ctx: &CliCtx, dry_run: bool) -> Result<String, CliError> {
    if !dry_run {
        ctx.runnable()?;
    }
    let d = ctx.driver()?;
    // A Notion project must never fall back to the GitHub queue.
    if d.config().intake && d.config().uses_notion() {
        return Err(CliError::Refused(
            "intake: the Notion source is not available in this version".to_string(),
        ));
    }
    let source = GithubSource::new(d.config(), d.raw_tracker());
    let outcome = factory_engine::run_intake(&d, &source, dry_run)?;
    Ok(render_outcome(&outcome))
}

fn render_outcome(outcome: &IntakeOutcome) -> String {
    match outcome {
        IntakeOutcome::Off => "intake is off".to_string(),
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
