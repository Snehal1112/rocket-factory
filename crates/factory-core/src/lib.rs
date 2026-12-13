//! Board model, ledger, config, risk, verdict and budget rules for the factory driver.
pub mod agent_drift;
pub mod agents;
pub mod board;
pub mod budget;
pub mod cargo_lock;
pub mod commitmsg;
pub mod config;
pub mod cost;
pub mod error;
pub mod fsutil;
mod gate;
pub mod gate_record;
pub mod home;
pub mod homeconfig;
pub mod ids;
pub mod layout;
pub mod ledger;
pub mod outcome_lines;
pub mod park;
pub mod preset;
pub mod probe;
pub mod project;
pub mod resolve;
pub mod risk;
pub mod settings_block;
pub mod stage;
#[cfg(test)]
mod test_support;
pub mod trend;
pub mod verdict;
pub mod version;

/// The global `/factory` slash command that `factory install` writes.
pub const GLOBAL_COMMAND: &str = include_str!("../assets/global-command.md");

/// The Claude Code harness notes, also the tail of `GLOBAL_COMMAND`.
pub const TOOL_MAP_CLAUDE: &str = include_str!("../assets/tool-map-claude.md");

/// The Codex harness notes, appended to the Codex skill and agent text.
pub const TOOL_MAP_CODEX: &str = include_str!("../assets/tool-map-codex.md");

/// The Codex map without its command-only `### Model option` section.
pub fn codex_runtime_tool_map() -> String {
    without_section(TOOL_MAP_CODEX, "### Model option")
}

/// Drops the `heading` line and its body, up to the next `### ` or `## ` line or the end.
fn without_section(map: &str, heading: &str) -> String {
    if !map.lines().any(|l| l == heading) {
        return map.to_string();
    }
    let mut kept: Vec<&str> = Vec::new();
    let mut skipping = false;
    for line in map.lines() {
        if line == heading {
            skipping = true;
        } else if skipping && (line.starts_with("### ") || line.starts_with("## ")) {
            skipping = false;
        }
        if !skipping {
            kept.push(line);
        }
    }
    while kept.last().is_some_and(|l| l.trim().is_empty()) {
        kept.pop();
    }
    let mut out = kept.join("\n");
    out.push('\n');
    out
}

pub use agent_drift::{agent_drift, rules_marker};
pub use agents::agents_json;
pub use board::{
    is_full_sha, ApproveFlags, Board, BuilderLast, ChecksPass, Draft, Job, JobTokens, LastReview,
    Lease, ReviewState, SeriesPos, StageEntry, TaskSession, DRAFT_STAGES,
};
pub use budget::{budget_state, weighted_tokens, BudgetState};
pub use cargo_lock::{
    check_path_packages, compare_locks, deleted_member, manifest_keys_diff, CargoTarget,
    CargoVerdict, LockDiff, PathPackage,
};
pub use commitmsg::{
    append_footers, blocked_reason, build_job_message, builder_rulings, builder_status,
    check_job_subject, check_note, fallback_note, has_footer, is_repo_name, issue_footer,
    note_bullets, parse_builder_status, parse_commit_note, parse_issue_refs, parse_issues,
    strip_spans, title_subject, validate_message, wrap_bullet, wrap_paragraph, BuilderStatus,
    CommitNote, IssueRef, JobMessage, NoteSection, COMMIT_BEGIN, COMMIT_END, MAX_JOB_BULLETS,
    MAX_JOB_SUBJECT_CHARS, MAX_SUBJECT_CHARS,
};
pub use config::{
    builder_program_ok, check_kb_path, ignored_keys_in, is_env_assignment, resolve_kb_path,
    CheckRule, Config, CostMarker, KbPathError, IGNORED_COMMIT_KEYS, NEVER_ALLOWED_PROGRAMS,
    READ_ONLY_GIT,
};
pub use cost::{
    count_tasks, estimate_for, group_of, has_bad_count, stats, usage_summary, CostsFile, Estimate,
    GroupStats, JobCost, SizeGroup, Spread, Thresholds, UsageSummary, USAGE_COUNT_FIELDS,
};
pub use error::CoreError;
pub use fsutil::write_atomic;
pub use gate::{
    added_test_files, code_paths_of, gate_uncovered, uncovered_code_paths, uncovered_paths,
    Uncovered,
};
pub use home::Home;
pub use homeconfig::HomeConfig;
pub use ids::{
    job_dir_name, next_job_id, next_series_id, normalize_id, normalize_notion_id, slugify,
};
pub use layout::{
    agent_files_rel_dir, agents_file, claude_commands_dir, codex_home_from_env,
    codex_home_skills_dir, codex_skills_dir, codex_user_skill_roots,
    codex_user_skill_roots_from_env, codex_worktree_skills_dir, is_agent_file_name,
    plugin_rel_files, Layout, Scope, BOARD_FILE, CHILDREN_PREFIX, FACTORY_AGENTS_REL_DIR,
    FACTORY_OVERRIDE_REL_FILE, FACTORY_RISK_GLOB, MARKETPLACE_REL_FILE, PROJECT_AGENTS_DIR,
    PROJECT_LEASE_FILE, PROJECT_STATE_DIR, PROJECT_WORKTREES_DIR, STATE_JOBS_DIR,
};
pub use ledger::{Ledger, TaskState};
pub use park::{
    next_with_resume, no_resume_refusal, park_commands, park_summary, ParkKind, ParkPart,
    ParkRecord, ResumeAt, PARK_FILE, PART_CAP,
};
pub use probe::{
    allowed_skill_entries, evaluate, evaluate_with_absent, expected_channels, parse_probe_answer,
    probe_prompt, Channel, Harness, ProbeAnswer, ProbeReport, ProbeRole, RoleProbe,
    KNOWN_BUILTIN_SKILLS, NOT_INSTALLED,
};
pub use resolve::{resolve, AgentFile, BaseTipFiles, Resolved};
pub use risk::{cargo_clearable, classify_paths, glob_match, DiffClass};
pub use stage::Stage;
pub use trend::{
    build_trend, GroupTrend, MarkerTrend, Side, TrendReport, MIN_JOBS_PER_SIDE, VERDICT_BAND_PCT,
};
pub use verdict::{
    combine_verdicts, open_blockers, open_minors, parse_verdict, Verdict, REVIEW_ROLES,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_runtime_tool_map_drops_only_the_model_option_section() {
        let map = codex_runtime_tool_map();
        assert!(!map.contains("### Model option"));
        assert!(!map.contains("$factory"));
        assert!(!map.contains("this Codex skill"));
        assert!(map.contains("## Harness notes: Codex"));
        assert!(map.contains("### Task list"));
        assert!(map.contains("### Commit"));
        for heading in TOOL_MAP_CODEX
            .lines()
            .filter(|l| l.starts_with("### ") && *l != "### Model option")
        {
            assert!(map.contains(heading), "lost {heading}");
        }
        let middle = "## H\n\n### A\n\na\n\n### Model option\n\nm\n\n### B\n\nb\n";
        let cut = without_section(middle, "### Model option");
        assert_eq!(cut, "## H\n\n### A\n\na\n\n### B\n\nb\n");
        let plain = "## H\n\n### A\n\na\n";
        assert_eq!(without_section(plain, "### Model option"), plain);
    }
}
