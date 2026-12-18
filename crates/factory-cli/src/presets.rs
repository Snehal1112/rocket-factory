//! The `factory presets` commands. They work on the factory home and need no repository.

use std::path::Path;

use factory_core::preset::RefreshReport;
use factory_core::{preset, Home};

use crate::cli::PresetsCmd;
use crate::CliError;

pub fn run(home: &Home, cmd: PresetsCmd) -> Result<String, CliError> {
    match cmd {
        PresetsCmd::Refresh { force, allow_stale } => refresh(home, force, allow_stale),
    }
}

fn refresh(home: &Home, force: bool, allow_stale: bool) -> Result<String, CliError> {
    refresh_from(home, force, allow_stale, &preset::build_source_dir())
}

/// Refreshes the home, unless the presets in `source` differ from the text built into this binary.
///
/// `allow_stale` skips that check, and `force` does not.
pub fn refresh_from(
    home: &Home,
    force: bool,
    allow_stale: bool,
    source: &Path,
) -> Result<String, CliError> {
    if !allow_stale {
        let stale = preset::stale_files(source);
        if let Some(first) = stale.first() {
            return Err(CliError::Refused(format!(
                "this build is older than the presets in {} ({} files differ, first: {first}); run cargo build -j4 -p factory-cli, or pass --allow-stale",
                source.display(),
                stale.len()
            )));
        }
    }
    let report = preset::refresh(&home.presets_dir(), force)?;
    let mut lines = report_lines(&report, false);
    if !report.refused.is_empty() {
        lines.push(
            "refused files differ from every known text, use --force to overwrite them".to_string(),
        );
    }
    Ok(lines.join("\n"))
}

/// The outcome lines and the count line of a refresh.
/// With `dry_run`, `written` and `updated` lines get the prefix `would `.
pub(crate) fn report_lines(report: &RefreshReport, dry_run: bool) -> Vec<String> {
    let prefix = if dry_run { "would " } else { "" };
    let mut lines = Vec::new();
    for (label, paths, would) in [
        ("written", &report.written, prefix),
        ("updated", &report.updated, prefix),
        ("unchanged", &report.skipped, ""),
        ("refused", &report.refused, ""),
    ] {
        for path in paths {
            lines.push(format!("{would}{label}: {}", path.display()));
        }
    }
    lines.push(format!(
        "{} written, {} updated, {} unchanged, {} refused",
        report.written.len(),
        report.updated.len(),
        report.skipped.len(),
        report.refused.len()
    ));
    lines
}
