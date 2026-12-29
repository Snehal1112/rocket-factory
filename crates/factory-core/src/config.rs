use crate::error::CoreError;
use crate::ids::normalize_notion_id;
use crate::risk::glob_match;
use crate::verdict::REVIEW_ROLES;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Default per-job budget in weighted tokens. A config file can set its own.
pub const DEFAULT_JOB_BUDGET_WEIGHTED: u64 = 1_000_000;

/// The commit settings that no longer do anything. Old files may still set them.
pub const IGNORED_COMMIT_KEYS: [&str; 5] = [
    "commit_model",
    "commit_subagents",
    "commit_budget_weighted",
    "commit_batch",
    "commit_plugins",
];

/// The ignored keys the TOML text sets at the top level or in its `[settings]` table, in constant order.
/// Text that does not parse gives an empty list.
pub fn ignored_keys_in(text: &str) -> Vec<&'static str> {
    let Ok(table) = toml::from_str::<toml::Table>(text) else {
        return Vec::new();
    };
    let settings = table.get("settings").and_then(|v| v.as_table());
    IGNORED_COMMIT_KEYS
        .into_iter()
        .filter(|k| table.contains_key(*k) || settings.is_some_and(|s| s.contains_key(*k)))
        .collect()
}

/// Path-based risk list from spec decision 6. Matching ignores case.
const DEFAULT_RISK: &[&str] = &[
    "src-tauri/**",
    "**/Cargo.toml",
    "**/Cargo.lock",
    "**/.cargo/**",
    "**/rust-toolchain*",
    "**/package.json",
    "**/tauri.conf.json",
    "**/*auth*",
    "**/*secret*",
    "**/*trust*",
    "**/*csp*",
    "crates/rocket-infra/**",
    "crates/rocket-shared/src/event*",
    "crates/rocket-shared/src/events/**",
    ".claude/settings.json",
    ".claude/settings.local.json",
    ".claude/harness/**",
    ".claude/factory/hooks/**",
    ".claude/factory/config.toml",
];

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckRule {
    pub paths: Vec<String>,
    #[serde(default)]
    pub commands: Vec<String>,
    /// Format commands, planned after `commands`. Their results show as the `format` gate.
    #[serde(default)]
    pub format: Vec<String>,
    /// When true, a `format` command of this rule also fails when it exits 0 but prints to stdout.
    /// For tools such as `gofmt -l`, which list unformatted files and still exit 0.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub format_fails_on_output: bool,
    /// Lint commands, planned after `format`. Their results show as the `lint` gate.
    #[serde(default)]
    pub lint: Vec<String>,
}

impl CheckRule {
    pub fn matches(&self, path: &str) -> bool {
        self.paths.iter().any(|p| glob_match(p, path))
    }

    /// Every command template of the rule: `commands`, then `format`, then `lint`.
    pub fn all_commands(&self) -> impl Iterator<Item = &String> {
        self.commands.iter().chain(&self.format).chain(&self.lint)
    }
}

/// A named change point for the cost trend report: the first job that ran with the change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CostMarker {
    pub name: String,
    pub job: String,
}

/// Refuses a blank, long or duplicate marker name and a job that is not a number.
fn validate_cost_markers(markers: &[CostMarker]) -> Result<(), CoreError> {
    let mut seen: Vec<&str> = Vec::new();
    for (i, m) in markers.iter().enumerate() {
        let reason = if m.name.trim().is_empty() {
            return Err(CoreError::Config(format!(
                "cost marker #{}: name must not be empty",
                i + 1
            )));
        } else if m.name.chars().count() > 40 {
            "name must be at most 40 characters"
        } else if m.name.chars().any(char::is_control) {
            "name must not contain a control character"
        } else if m.job.is_empty() || !m.job.chars().all(|c| c.is_ascii_digit()) {
            "job must be a job id of digits"
        } else if seen.contains(&m.name.as_str()) {
            "name is used twice"
        } else {
            seen.push(&m.name);
            continue;
        };
        return Err(CoreError::Config(format!(
            "cost marker \"{}\": {reason}",
            m.name
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub risk_paths: Vec<String>,
    /// Lets a diff that only touches Cargo files skip the risky stop when no outside code changed.
    pub cargo_lock_check: bool,
    pub diff_cap_lines: u32,
    pub budget_weighted: u64,
    pub fix_rounds: u32,
    /// Fix rounds a risky diff may use. `None` means the same as `fix_rounds`.
    pub risky_fix_rounds: Option<u32>,
    pub stall_minutes: u32,
    /// Free space in MB that the worktree and the factory home each need before a builder starts. 0 turns the check off.
    pub min_free_disk_mb: u64,
    pub builder_model: String,
    pub reviewer_model: String,
    /// A stronger reviewer model for risky or large diffs. The same name as `reviewer_model` turns the switch off.
    pub reviewer_model_large: Option<String>,
    /// A round diff with more changed lines than this uses `reviewer_model_large`.
    pub reviewer_large_over_lines: u32,
    /// Whether a diff that is only large gives the security reviewer the large model.
    pub security_large_on_size: bool,
    /// A stronger builder model for fix rounds after `escalate_after_fix_rounds` failed ones.
    /// TOML cannot unset it, so `escalate_after_fix_rounds` at or above `fix_rounds` turns escalation off.
    pub escalation_model: Option<String>,
    /// Fix rounds spent before the next one escalates the builder. At or above `fix_rounds` it never escalates.
    pub escalate_after_fix_rounds: u32,
    /// Most direct dependents a `{dependents}` check command expands to. The rest are skipped with a note.
    pub dependents_cap: u32,
    /// Path globs that no check covers on purpose. They are never reported as uncovered.
    pub unchecked_paths: Vec<String>,
    /// Ignored: the driver writes commit messages. Kept so old files load.
    #[serde(skip_serializing)]
    pub commit_model: String,
    /// Ignored: the driver writes commit messages. Kept so old files load.
    #[serde(skip_serializing)]
    pub commit_subagents: bool,
    /// Ignored: the driver writes commit messages. Kept so old files load.
    #[serde(skip_serializing)]
    pub commit_budget_weighted: u64,
    /// Ignored: the driver writes commit messages. Kept so old files load.
    #[serde(skip_serializing)]
    pub commit_batch: bool,
    /// Give each task builder only its own task instead of the whole plan and spec.
    pub builder_excerpt: bool,
    /// Ask each new-task builder to run the `simplify` skill on its changes. Claude runs only.
    pub builder_simplify: bool,
    /// After a merge, file the follow-up tickets and close the parent tickets. On by default; set false to turn it off.
    pub tickets_on_merge: bool,
    /// After a merge, remove the job's worktree and branch unless the worktree holds uncommitted work. On by default.
    pub cleanup_on_merge: bool,
    /// After a merge, file one ticket for the open `[minor]` review findings. On by default.
    pub minor_tickets: bool,
    /// Write `gates.jsonl` in each job folder for the dashboard gate strip. Off by default.
    pub gate_record: bool,
    /// Turn on polling for labelled GitHub issues and `factory intake`. Off by default.
    pub intake: bool,
    /// The label that makes an open issue eligible. Not empty, no comma.
    pub intake_label: String,
    /// Priority labels, highest first, no duplicates. An issue without one sorts last.
    pub priority_labels: Vec<String>,
    /// Minutes between polls of `factoryd`. At least 1.
    pub intake_poll_minutes: u32,
    /// Logins whose label counts. Empty means the `gh` user the factory runs as.
    pub intake_trusted: Vec<String>,
    /// The model of the drafter agent.
    pub intake_model: String,
    /// Per-run cap on weighted tokens for the drafter of one issue.
    pub intake_budget_weighted: u64,
    /// Where intake takes its work from, `github` or `notion`.
    pub intake_source: String,
    /// A file that holds the Notion token. Absolute or `~/`.
    pub notion_token_file: Option<String>,
    /// Id of the data source of the Notion database, with or without dashes.
    pub notion_data_source: Option<String>,
    /// The App value this project answers to.
    pub notion_app: Option<String>,
    /// Notion user ids whose last edit makes a ready card eligible.
    pub notion_trusted: Vec<String>,
    /// Name of the select property that holds the app.
    pub notion_app_property: String,
    /// Name of the status or select property that holds the status.
    pub notion_status_property: String,
    /// Name of the select property that holds the priority. Empty turns priorities off.
    pub notion_priority_property: String,
    /// Priority values, highest first, no duplicates. A card without one sorts last.
    pub notion_priorities: Vec<String>,
    /// The status of a card the factory may take.
    pub notion_status_ready: String,
    /// The status of a card the factory is working on.
    pub notion_status_running: String,
    /// The status of a merged card.
    pub notion_status_done: String,
    /// The status of a card the factory gave up on.
    pub notion_status_failed: String,
    /// The status of a new leftover card.
    pub notion_status_backlog: String,
    /// Run the spec reviewer agent in `factory new`. The risky-decision check runs whatever this is.
    pub spec_review: bool,
    /// Per-run cap on weighted tokens for one spec review run.
    pub spec_review_budget_weighted: u64,
    /// The Rocket knowledge base folder. `None` turns the KB read side and refresh off.
    pub kb_path: Option<String>,
    pub kb_model: String,
    /// Per-run cap on weighted tokens for one KB refresh run.
    pub kb_budget_weighted: u64,
    /// Whether the KB refresh commits its edits in the KB folder.
    pub kb_auto_commit: bool,
    /// A plan under this many bytes is a small job.
    pub size_small_max_bytes: u64,
    /// A plan up to this many bytes is a medium job, a bigger one is complex.
    pub size_medium_max_bytes: u64,
    /// Named change points for `factory costs --trend`.
    pub cost_markers: Vec<CostMarker>,
    /// The branch jobs start from and merge into.
    pub base_branch: String,
    /// Files or folders the builder reads before it starts, such as `CLAUDE.md`.
    pub read_first: Vec<String>,
    /// Rules added to the builder prompt, one sentence each.
    pub builder_rules: Vec<String>,
    /// Example check commands named to the builder, one command each.
    pub check_hints: Vec<String>,
    /// Commands that prepare a job worktree, run in order before the first build and before checks.
    pub setup: Vec<String>,
    /// Rules added to the reviewer prompt, one sentence each.
    pub reviewer_rules: Vec<String>,
    /// The review roles a new job gets, from `code` and `security`. Must include `code`.
    pub reviewers: Vec<String>,
    /// Rules added to the security reviewer prompt, one sentence each.
    pub security_rules: Vec<String>,
    /// Rules for the plans the `/factory` command writes. The driver never puts them in a prompt.
    pub plan_rules: Vec<String>,
    pub checks: Vec<CheckRule>,
    /// Globs of the paths that count as code. Empty means every path that is not a doc path.
    pub code_paths: Vec<String>,
    /// Globs of the test paths. Empty means the built-in list.
    pub test_paths: Vec<String>,
    /// Substrings of an added line that mark a test. Empty means the built-in list.
    pub test_markers: Vec<String>,
    /// Park a code diff that adds no test. Off by default.
    pub require_tests: bool,
    /// Prompt cache lifetime for every agent run, `5m` or `1h`. `None` leaves the choice to `claude`.
    pub cache_ttl: Option<String>,
    /// The agent CLI for every run, `claude` or `codex`. `None` means `claude`.
    pub agent_cli: Option<String>,
    /// Let this project's Claude agents bill the API key from the environment. `Some(false)`
    /// always strips the key. `None` leaves the choice to `FACTORY_ALLOW_API_KEY`.
    pub allow_api_key: Option<bool>,
    /// A file that holds the Anthropic API key for this project only. Absolute or `~/`. The key
    /// itself is never stored in the config.
    pub api_key_file: Option<String>,
    /// File log level: error, warn, info, debug or trace. `None` means info.
    pub log_level: Option<String>,
    /// Give builder runs their own permission mode and tool allowlist. On by default.
    pub builder_permissions: bool,
    /// Extra `Bash(...)` allowlist entries for builder runs.
    pub builder_allow: Vec<String>,
    /// Resume the previous task's builder session for the next task of a plan. Off by default.
    pub builder_carry_session: bool,
    /// The largest end-of-task context, in tokens, that may be carried to the next task.
    pub builder_carry_max_ctx: u64,
    /// A fix round starts a fresh builder when the last builder's cache expired and its end context was above this.
    pub fix_fresh_over_ctx: u64,
    /// Claude Code plugins builder runs load, by name or `name@marketplace`. Every other plugin is off.
    pub builder_plugins: Vec<String>,
    /// Claude Code plugins reviewer runs load. Every other plugin is off.
    pub reviewer_plugins: Vec<String>,
    /// Ignored: the driver writes commit messages. Kept so old files load.
    #[serde(skip_serializing)]
    pub commit_plugins: Vec<String>,
    /// Claude Code plugins KB refresh runs load. Every other plugin is off.
    pub kb_plugins: Vec<String>,
    /// True only for a fail-closed config. Never read from the file.
    #[serde(skip)]
    pub degraded: bool,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            risk_paths: DEFAULT_RISK.iter().map(|s| s.to_string()).collect(),
            cargo_lock_check: true,
            diff_cap_lines: 4000,
            budget_weighted: DEFAULT_JOB_BUDGET_WEIGHTED,
            fix_rounds: 2,
            risky_fix_rounds: None,
            stall_minutes: 10,
            min_free_disk_mb: 2048,
            builder_model: "claude-sonnet-5-5".to_string(),
            reviewer_model: "claude-sonnet-5-5".to_string(),
            reviewer_model_large: Some("claude-opus-5-5".to_string()),
            reviewer_large_over_lines: 800,
            security_large_on_size: false,
            escalation_model: Some("claude-opus-5-5".to_string()),
            escalate_after_fix_rounds: 1,
            dependents_cap: 6,
            unchecked_paths: Vec::new(),
            commit_model: "claude-sonnet-5-5".to_string(),
            commit_subagents: false,
            commit_budget_weighted: 60_000,
            commit_batch: true,
            builder_excerpt: true,
            builder_simplify: true,
            tickets_on_merge: true,
            cleanup_on_merge: true,
            minor_tickets: true,
            gate_record: false,
            intake: false,
            intake_label: "factory".to_string(),
            priority_labels: ["priority: P0", "priority: P1", "priority: P2"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            intake_poll_minutes: 15,
            intake_trusted: Vec::new(),
            intake_model: "claude-opus-5-5".to_string(),
            intake_budget_weighted: 400_000,
            intake_source: "github".to_string(),
            notion_token_file: None,
            notion_data_source: None,
            notion_app: None,
            notion_trusted: Vec::new(),
            notion_app_property: "App".to_string(),
            notion_status_property: "Status".to_string(),
            notion_priority_property: "Priority".to_string(),
            notion_priorities: ["P0", "P1", "P2"].iter().map(|s| s.to_string()).collect(),
            notion_status_ready: "Ready".to_string(),
            notion_status_running: "Building".to_string(),
            notion_status_done: "Done".to_string(),
            notion_status_failed: "Needs attention".to_string(),
            notion_status_backlog: "Backlog".to_string(),
            spec_review: true,
            spec_review_budget_weighted: 100_000,
            kb_path: None,
            kb_model: "claude-sonnet-5-5".to_string(),
            kb_budget_weighted: 150_000,
            kb_auto_commit: false,
            size_small_max_bytes: 12_288,
            size_medium_max_bytes: 25_600,
            cost_markers: Vec::new(),
            base_branch: "main".to_string(),
            read_first: Vec::new(),
            builder_rules: Vec::new(),
            check_hints: Vec::new(),
            setup: Vec::new(),
            reviewer_rules: Vec::new(),
            reviewers: vec!["code".to_string()],
            security_rules: Vec::new(),
            plan_rules: Vec::new(),
            checks: Vec::new(),
            code_paths: Vec::new(),
            test_paths: Vec::new(),
            test_markers: Vec::new(),
            require_tests: false,
            cache_ttl: None,
            agent_cli: None,
            allow_api_key: None,
            api_key_file: None,
            log_level: None,
            builder_permissions: true,
            builder_allow: Vec::new(),
            builder_carry_session: true,
            builder_carry_max_ctx: 45_000,
            fix_fresh_over_ctx: 60_000,
            builder_plugins: vec!["superpowers".to_string()],
            reviewer_plugins: Vec::new(),
            commit_plugins: vec!["dev-workflow-skills".to_string()],
            kb_plugins: Vec::new(),
            degraded: false,
        }
    }
}

impl Config {
    /// The agent CLI, `claude` when unset.
    pub fn agent_cli(&self) -> &str {
        self.agent_cli.as_deref().unwrap_or("claude")
    }

    /// The file log level, `info` when unset.
    pub fn log_level_or_default(&self) -> &str {
        self.log_level.as_deref().unwrap_or("info")
    }

    /// The plugins a run of `role` loads. A role without its own list loads none.
    pub fn plugins_for(&self, role: &str) -> &[String] {
        match role {
            "builder" => &self.builder_plugins,
            "reviewer" | "security-review" => &self.reviewer_plugins,
            "kb" => &self.kb_plugins,
            _ => &[],
        }
    }

    /// The skill (or skill group) the agent text of `role` names, if any.
    pub fn named_skill_for(role: &str) -> Option<&'static str> {
        match role {
            "kb" => Some("kb-refresh"),
            _ => None,
        }
    }

    /// The skills a run of `role` may see: its plugins plus the skill its agent text names.
    pub fn skill_allow_for(&self, role: &str) -> Vec<String> {
        let mut allow = self.plugins_for(role).to_vec();
        let Some(named) = Self::named_skill_for(role) else {
            return allow;
        };
        if !allow.iter().any(|e| e.split('@').next() == Some(named)) {
            allow.push(named.to_string());
        }
        allow
    }

    /// Every path matches `**`, so every diff is risky and nothing auto-merges.
    pub fn fail_closed() -> Config {
        Config {
            risk_paths: vec!["**".to_string()],
            code_paths: vec!["**".to_string()],
            degraded: true,
            ..Config::default()
        }
    }

    /// The fix rounds a diff may use, with the risky limit when the diff is risky.
    pub fn fix_rounds_for(&self, risky: bool) -> u32 {
        if risky {
            self.risky_fix_rounds.unwrap_or(self.fix_rounds)
        } else {
            self.fix_rounds
        }
    }

    pub fn parse(text: &str) -> Result<Config, CoreError> {
        let mut cfg: Config = toml::from_str(text).map_err(|e| CoreError::Config(e.to_string()))?;
        // The default large reviewer and escalation model are Claude models, so a Codex config without the key gets none.
        if cfg.agent_cli() == "codex" {
            let table: toml::Table =
                toml::from_str(text).map_err(|e| CoreError::Config(e.to_string()))?;
            if !table.contains_key("reviewer_model_large") {
                cfg.reviewer_model_large = None;
            }
            if !table.contains_key("escalation_model") {
                cfg.escalation_model = None;
            }
        }
        if cfg.diff_cap_lines == 0 || cfg.budget_weighted == 0 {
            return Err(CoreError::Config(
                "diff_cap_lines and budget_weighted must be above zero".into(),
            ));
        }
        if cfg.kb_budget_weighted == 0 || cfg.spec_review_budget_weighted == 0 {
            return Err(CoreError::Config(
                "kb_budget_weighted and spec_review_budget_weighted must be above zero".into(),
            ));
        }
        let label = &cfg.intake_label;
        if label.trim().is_empty()
            || label.trim() != label
            || label.contains(',')
            || label.starts_with('-')
            || ["factory: running", "factory: needs-human", "factory: done"]
                .iter()
                .any(|state| label.eq_ignore_ascii_case(state))
        {
            return Err(CoreError::Config(
                "intake_label must not be empty, have surrounding whitespace, contain a comma, start with '-' or be a factory state label".into(),
            ));
        }
        if cfg.priority_labels.iter().any(|l| l.trim().is_empty()) {
            return Err(CoreError::Config(
                "priority_labels must not hold an empty label".into(),
            ));
        }
        if cfg
            .priority_labels
            .iter()
            .enumerate()
            .any(|(i, l)| cfg.priority_labels[..i].contains(l))
        {
            return Err(CoreError::Config(
                "priority_labels must not repeat a label".into(),
            ));
        }
        if cfg.intake_trusted.iter().any(|l| l.trim().is_empty()) {
            return Err(CoreError::Config(
                "intake_trusted must not hold an empty login".into(),
            ));
        }
        if cfg.intake_poll_minutes == 0 || cfg.intake_budget_weighted == 0 {
            return Err(CoreError::Config(
                "intake_poll_minutes and intake_budget_weighted must be above zero".into(),
            ));
        }
        cfg.check_notion()?;
        let models = [
            &cfg.builder_model,
            &cfg.reviewer_model,
            &cfg.kb_model,
            &cfg.intake_model,
        ];
        if models.iter().any(|m| m.trim().is_empty()) {
            return Err(CoreError::Config("model names must not be empty".into()));
        }
        // The factory runs Sonnet and Opus only, so a Fable model makes the config invalid.
        let named = [
            ("builder_model", Some(cfg.builder_model.as_str())),
            ("reviewer_model", Some(cfg.reviewer_model.as_str())),
            ("reviewer_model_large", cfg.reviewer_model_large.as_deref()),
            ("escalation_model", cfg.escalation_model.as_deref()),
            ("kb_model", Some(cfg.kb_model.as_str())),
        ];
        if let Some((key, _)) = named
            .iter()
            .find(|(_, m)| m.is_some_and(|m| m.to_lowercase().contains("fable")))
        {
            return Err(CoreError::Config(format!(
                "{key} must not be a Fable model"
            )));
        }
        if cfg.reviewer_large_over_lines == 0 {
            return Err(CoreError::Config(
                "reviewer_large_over_lines must be above zero".into(),
            ));
        }
        if cfg
            .reviewer_model_large
            .as_deref()
            .is_some_and(|m| m.trim().is_empty())
        {
            return Err(CoreError::Config(
                "reviewer_model_large must not be empty when it is set".into(),
            ));
        }
        if cfg
            .escalation_model
            .as_deref()
            .is_some_and(|m| m.trim().is_empty())
        {
            return Err(CoreError::Config(
                "escalation_model must not be empty when it is set".into(),
            ));
        }
        if cfg.size_small_max_bytes == 0 || cfg.size_small_max_bytes >= cfg.size_medium_max_bytes {
            return Err(CoreError::Config(
                "size_small_max_bytes must be above zero and below size_medium_max_bytes".into(),
            ));
        }
        validate_cost_markers(&cfg.cost_markers)?;
        if cfg.kb_path.as_deref().is_some_and(|p| p.trim().is_empty()) {
            return Err(CoreError::Config(
                "kb_path must not be empty when it is set".into(),
            ));
        }
        if let Some(path) = cfg.kb_path.as_deref() {
            check_kb_path(path).map_err(|e| CoreError::Config(e.to_string()))?;
        }
        if cfg.builder_carry_max_ctx == 0 {
            return Err(CoreError::Config(
                "builder_carry_max_ctx must be above 0".into(),
            ));
        }
        if cfg
            .cache_ttl
            .as_deref()
            .is_some_and(|t| t != "5m" && t != "1h")
        {
            return Err(CoreError::Config(
                "cache_ttl must be \"5m\" or \"1h\" when it is set".into(),
            ));
        }
        if cfg
            .agent_cli
            .as_deref()
            .is_some_and(|c| c != "claude" && c != "codex")
        {
            return Err(CoreError::Config(
                "agent_cli must be \"claude\" or \"codex\" when it is set".into(),
            ));
        }
        if let Some(file) = cfg.api_key_file.as_deref() {
            if !is_absolute_or_home(file) {
                return Err(CoreError::Config(
                    "api_key_file must be an absolute path or start with ~/".into(),
                ));
            }
            if cfg.allow_api_key == Some(false) {
                return Err(CoreError::Config(
                    "api_key_file cannot be set while allow_api_key is false".into(),
                ));
            }
        }
        if cfg.agent_cli() == "codex"
            && (cfg.allow_api_key == Some(true) || cfg.api_key_file.is_some())
        {
            return Err(CoreError::Config(
                "allow_api_key and api_key_file need agent_cli = \"claude\"".into(),
            ));
        }
        if cfg
            .log_level
            .as_deref()
            .is_some_and(|l| !["error", "warn", "info", "debug", "trace"].contains(&l))
        {
            return Err(CoreError::Config(
                "log_level must be one of error, warn, info, debug, trace when it is set".into(),
            ));
        }
        if let Err(why) = check_branch_name(&cfg.base_branch) {
            return Err(CoreError::Config(format!("base_branch: {why}")));
        }
        for entry in &cfg.builder_allow {
            if let Err(why) = check_builder_allow(entry) {
                return Err(CoreError::Config(format!("builder_allow: {why}")));
            }
        }
        for (key, lines) in [
            ("read_first", &cfg.read_first),
            ("builder_rules", &cfg.builder_rules),
            ("check_hints", &cfg.check_hints),
            ("reviewer_rules", &cfg.reviewer_rules),
            ("security_rules", &cfg.security_rules),
            ("plan_rules", &cfg.plan_rules),
            ("setup", &cfg.setup),
        ] {
            if lines
                .iter()
                .any(|l| l.trim().is_empty() || l.contains('\n') || l.contains('\r'))
            {
                return Err(CoreError::Config(format!(
                    "{key}: every line must be one non-empty line"
                )));
            }
        }
        let roles_ok = cfg
            .reviewers
            .iter()
            .all(|r| REVIEW_ROLES.contains(&r.as_str()))
            && cfg.reviewers.iter().any(|r| r == "code")
            && cfg
                .reviewers
                .iter()
                .enumerate()
                .all(|(i, r)| !cfg.reviewers[..i].contains(r));
        if !roles_ok {
            return Err(CoreError::Config(
                "reviewers: must be a list of unique roles from code, security and must include code"
                    .to_string(),
            ));
        }
        for (key, names) in [
            ("builder_plugins", &cfg.builder_plugins),
            ("reviewer_plugins", &cfg.reviewer_plugins),
            ("kb_plugins", &cfg.kb_plugins),
        ] {
            if names
                .iter()
                .any(|n| n.is_empty() || n.contains(char::is_whitespace))
            {
                return Err(CoreError::Config(format!(
                    "{key}: every plugin name must be one non-empty word"
                )));
            }
        }
        Ok(cfg)
    }

    /// The Notion rules. The keys a Notion project needs are only required while intake is on.
    fn check_notion(&self) -> Result<(), CoreError> {
        let bad = |why: String| Err(CoreError::Config(why));
        // A name with surrounding whitespace would never match the one in Notion.
        let blank = |name: &str| name.is_empty() || name.trim() != name;
        if self.intake_source != "github" && !self.uses_notion() {
            return bad("intake_source must be \"github\" or \"notion\"".into());
        }
        if let Some(file) = self.notion_token_file.as_deref() {
            if !is_absolute_or_home(file) {
                return bad("notion_token_file must be an absolute path or start with ~/".into());
            }
        }
        if self
            .notion_data_source
            .as_deref()
            .is_some_and(|id| normalize_notion_id(id).is_none())
        {
            return bad("notion_data_source must be a Notion id of 32 hex characters".into());
        }
        if self
            .notion_trusted
            .iter()
            .any(|id| normalize_notion_id(id).is_none())
        {
            return bad("notion_trusted must hold Notion user ids of 32 hex characters".into());
        }
        let statuses = [
            ("notion_status_ready", &self.notion_status_ready),
            ("notion_status_running", &self.notion_status_running),
            ("notion_status_done", &self.notion_status_done),
            ("notion_status_failed", &self.notion_status_failed),
            ("notion_status_backlog", &self.notion_status_backlog),
        ];
        let priority_property =
            Some(&self.notion_priority_property).filter(|name| !name.is_empty());
        let names = [
            ("notion_app", self.notion_app.as_ref()),
            ("notion_app_property", Some(&self.notion_app_property)),
            ("notion_status_property", Some(&self.notion_status_property)),
            ("notion_priority_property", priority_property),
        ];
        if let Some((key, _)) = names
            .into_iter()
            .chain(statuses.map(|(key, name)| (key, Some(name))))
            .find(|(_, name)| name.is_some_and(|n| blank(n)))
        {
            return bad(format!(
                "{key} must not be blank or have surrounding whitespace"
            ));
        }
        let priorities = &self.notion_priorities;
        if priorities
            .iter()
            .enumerate()
            .any(|(i, p)| blank(p) || priorities[..i].contains(p))
        {
            return bad("notion_priorities must not hold a blank or repeated value".into());
        }
        // Two equal statuses would let the factory pick its own card again.
        for (i, (key, name)) in statuses.iter().enumerate() {
            if let Some((other, _)) = statuses[..i]
                .iter()
                .find(|(_, n)| n.to_lowercase() == name.to_lowercase())
            {
                return bad(format!("{key} must differ from {other}, ignoring case"));
            }
        }
        if self.intake && self.uses_notion() {
            let missing = [
                ("notion_token_file", self.notion_token_file.is_none()),
                ("notion_data_source", self.notion_data_source.is_none()),
                ("notion_app", self.notion_app.is_none()),
                ("notion_trusted", self.notion_trusted.is_empty()),
            ];
            if let Some((key, _)) = missing.iter().find(|(_, missing)| *missing) {
                return bad(format!(
                    "{key} must be set when intake_source is \"notion\""
                ));
            }
        }
        Ok(())
    }

    /// True when intake takes its work from Notion instead of GitHub.
    pub fn uses_notion(&self) -> bool {
        self.intake_source == "notion"
    }

    pub fn try_load(path: &Path) -> Result<Config, CoreError> {
        let text = std::fs::read_to_string(path).map_err(|e| CoreError::io(path, e))?;
        Config::parse(&text)
    }

    /// The API key file with a leading `~` expanded. `None` when `api_key_file` is unset, or when `~` is used and `HOME` is unset or empty.
    /// It does not check that the file exists.
    pub fn api_key_path(&self) -> Option<PathBuf> {
        let path = self.api_key_file.as_deref()?;
        expand_home(path, std::env::var("HOME").ok().as_deref())
    }

    /// The Notion token file, expanded as `api_key_path` does. `None` when `notion_token_file` is unset.
    pub fn notion_token_path(&self) -> Option<PathBuf> {
        let path = self.notion_token_file.as_deref()?;
        expand_home(path, std::env::var("HOME").ok().as_deref())
    }

    /// The KB folder with a leading `~` expanded. `Ok(None)` when `kb_path` is unset.
    /// It does not check that the folder exists.
    pub fn kb_dir_checked(&self) -> Result<Option<PathBuf>, KbPathError> {
        match self.kb_path.as_deref() {
            None => Ok(None),
            Some(path) => resolve_kb_path(path, std::env::var("HOME").ok().as_deref()).map(Some),
        }
    }

    /// The KB folder, or `None` when `kb_path` is unset or invalid. Use `kb_dir_checked` to see why.
    pub fn kb_dir(&self) -> Option<PathBuf> {
        self.kb_dir_checked().ok().flatten()
    }

    /// Never fails. A missing or invalid file yields the fail-closed config.
    pub fn load(path: &Path) -> Config {
        match Config::try_load(path) {
            Ok(cfg) => cfg,
            Err(_) => Config::fail_closed(),
        }
    }
}

/// Why a `kb_path` cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KbPathError {
    #[error("kb_path {path} starts with ~ but HOME is unset or empty")]
    HomeUnset { path: String },
    #[error("kb_path {path} must be absolute or start with ~/")]
    NotAbsolute { path: String },
    #[error("kb_path {path} must not contain a .. component")]
    ParentDir { path: String },
    #[error("kb_path {path} may only contain ASCII letters, digits and / . _ - ~, not {ch:?}")]
    InvalidChar { path: String, ch: char },
}

/// The text rules for a `kb_path`. They need no environment.
pub fn check_kb_path(raw: &str) -> Result<(), KbPathError> {
    let path = || raw.to_string();
    if raw != "~" && !raw.starts_with("~/") && !raw.starts_with('/') {
        return Err(KbPathError::NotAbsolute { path: path() });
    }
    if raw.split('/').any(|part| part == "..") {
        return Err(KbPathError::ParentDir { path: path() });
    }
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '~');
    match raw.chars().find(|&c| !allowed(c)) {
        Some(ch) => Err(KbPathError::InvalidChar { path: path(), ch }),
        None => Ok(()),
    }
}

/// The text rules, then the `~` expansion with `home`.
pub fn resolve_kb_path(raw: &str, home: Option<&str>) -> Result<PathBuf, KbPathError> {
    check_kb_path(raw)?;
    expand_home(raw, home).ok_or_else(|| KbPathError::HomeUnset {
        path: raw.to_string(),
    })
}

/// The text rule for a secret file setting.
fn is_absolute_or_home(path: &str) -> bool {
    path.starts_with("~/") || Path::new(path).is_absolute()
}

/// Expands a leading `~/` or a lone `~` with `home`. Any other `~` stays as it is.
fn expand_home(path: &str, home: Option<&str>) -> Option<PathBuf> {
    let rest = if path == "~" {
        ""
    } else if let Some(rest) = path.strip_prefix("~/") {
        rest
    } else {
        return Some(PathBuf::from(path));
    };
    let home = home.filter(|h| !h.is_empty())?;
    Some(if rest.is_empty() {
        PathBuf::from(home)
    } else {
        Path::new(home).join(rest)
    })
}

/// Programs that no builder allowlist entry may name, and that are never derived.
pub const NEVER_ALLOWED_PROGRAMS: [&str; 25] = [
    "git", "rm", "rmdir", "curl", "sudo", "sh", "bash", "env", "xargs", "zsh", "dash", "ksh",
    "fish", "busybox", "source", ".", "eval", "exec", "command", "timeout", "nice", "nohup",
    "time", "stdbuf", "setsid",
];

/// The only git subcommands a `builder_allow` entry may name.
pub const READ_ONLY_GIT: [&str; 5] = ["status", "diff", "log", "show", "rev-parse"];

/// One `builder_allow` entry: `Bash(<command>:*)` or `Bash(<command>)`, with a safe program.
fn check_builder_allow(entry: &str) -> Result<(), String> {
    if entry.trim().is_empty() {
        return Err("must not be empty".into());
    }
    if entry.contains('\n') || entry.contains('\r') {
        return Err("must be one line".into());
    }
    if entry.chars().count() > 200 {
        return Err("must be at most 200 characters".into());
    }
    let form = "must be Bash(<command>:*) or Bash(<command>)";
    let inner = entry
        .strip_prefix("Bash(")
        .and_then(|rest| rest.strip_suffix(')'))
        .ok_or_else(|| form.to_string())?;
    let command = inner.strip_suffix(":*").unwrap_or(inner);
    if ["&", "|", ";", ">", "<", "`", "$("]
        .iter()
        .any(|op| command.contains(op))
    {
        return Err("must be one plain command, without shell operators".into());
    }
    if command.contains(['"', '\'', '\\', '*', '?']) {
        return Err("must not contain quotes, backslashes or wildcards".into());
    }
    let mut tokens: Vec<&str> = Vec::new();
    let mut words = command.split_whitespace();
    while let Some(word) = words.next() {
        if word == "-C" {
            words.next();
        } else if tokens.is_empty() && is_env_assignment(word) {
            continue;
        } else {
            tokens.push(word);
        }
    }
    let Some(first) = tokens.first() else {
        return Err("needs a command".into());
    };
    let program = first.rsplit('/').next().unwrap_or(first).to_lowercase();
    if program == "git" {
        let read_only = tokens
            .get(1)
            .is_some_and(|w| READ_ONLY_GIT.contains(&w.to_lowercase().as_str()));
        if !read_only {
            return Err("git is allowed only for status, diff, log, show and rev-parse".into());
        }
    } else if NEVER_ALLOWED_PROGRAMS.contains(&program.as_str()) || !builder_program_ok(first) {
        return Err(format!("{program} is not allowed"));
    }
    Ok(())
}

/// True when `word` is a program a builder may be granted: plain characters, and a basename
/// (lowercased) that is not in the never list.
pub fn builder_program_ok(word: &str) -> bool {
    if word.is_empty()
        || !word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/'))
    {
        return false;
    }
    let base = word.rsplit('/').next().unwrap_or(word).to_lowercase();
    !base.is_empty() && !NEVER_ALLOWED_PROGRAMS.contains(&base.as_str())
}

/// True for a `NAME=value` word, where NAME is letters, digits and `_` and does not start with
/// a digit.
pub fn is_env_assignment(word: &str) -> bool {
    match word.split_once('=') {
        Some((name, _)) => {
            !name.is_empty()
                && !name.starts_with(|c: char| c.is_ascii_digit())
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        None => false,
    }
}

/// A branch name git accepts, and not one of the factory's own job branches.
fn check_branch_name(name: &str) -> Result<(), &'static str> {
    if name.trim().is_empty() {
        return Err("must not be empty");
    }
    if name.starts_with('-')
        || name.starts_with('/')
        || name.ends_with('/')
        || name.ends_with(".lock")
        || name == "@"
    {
        return Err("is not a valid branch name");
    }
    if name.contains("..") || name.contains("@{") {
        return Err("is not a valid branch name");
    }
    if name
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || "~^:?*[\\".contains(c))
    {
        return Err("is not a valid branch name");
    }
    if name.starts_with("factory/") {
        return Err("must not start with factory/, that is the job branch prefix");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn default_risk_lists_cargo_config_and_toolchain() {
        let paths = Config::default().risk_paths;
        assert!(paths.iter().any(|p| p == "**/.cargo/**"), "{paths:?}");
        assert!(paths.iter().any(|p| p == "**/rust-toolchain*"), "{paths:?}");
    }

    #[test]
    fn min_free_disk_mb_defaults_to_2048() {
        assert_eq!(Config::default().min_free_disk_mb, 2048);
    }

    #[test]
    fn min_free_disk_mb_parses() {
        let c = Config::parse("min_free_disk_mb = 0").expect("ok");
        assert_eq!(c.min_free_disk_mb, 0);
        let c = Config::parse("min_free_disk_mb = 512").expect("ok");
        assert_eq!(c.min_free_disk_mb, 512);
    }

    #[test]
    fn risky_fix_rounds_defaults_to_fix_rounds() {
        let d = Config::default();
        assert_eq!(d.fix_rounds_for(true), 2);
        assert_eq!(d.fix_rounds_for(false), 2);
        assert_eq!(
            Config::parse("fix_rounds = 3")
                .expect("ok")
                .fix_rounds_for(true),
            3
        );
        let z = Config::parse("risky_fix_rounds = 0").expect("ok");
        assert_eq!(z.fix_rounds_for(true), 0);
        assert_eq!(z.fix_rounds_for(false), 2);
    }

    #[test]
    fn builder_allow_rejects_forbidden_and_malformed_entries() {
        for entry in [
            "Bash(git:*)",
            "Bash(git  commit:*)",
            "Bash(git -C x commit:*)",
            "Bash(/bin/rm:*)",
            "Bash(env sh:*)",
            "Bash(xargs rm:*)",
            "Bash(rm:*)",
            "Bash(rmdir x)",
            "Bash(curl:*)",
            "Bash(sudo:*)",
            "Bash(sh:*)",
            "Bash(bash -c x)",
            "Bash()",
            "Bash(:*)",
            "",
            "  ",
            "make",
            "Bash(make:*",
            "Bash(make:*)\nBash(ls:*)",
        ] {
            let body = format!("builder_allow = [{entry:?}]\n");
            let err = Config::parse(&body).expect_err(entry);
            assert!(err.to_string().contains("builder_allow:"), "{entry}: {err}");
        }
        let long = format!("Bash({}:*)", "a".repeat(200));
        let body = format!("builder_allow = [{long:?}]\n");
        Config::parse(&body).expect_err("201 or more characters");
    }

    #[test]
    fn builder_allow_rejects_shell_operators() {
        for entry in [
            "Bash(make && rm -rf x:*)",
            "Bash(make || true:*)",
            "Bash(make; ls:*)",
            "Bash(make | tee f:*)",
            "Bash(make > f:*)",
            "Bash(make < f:*)",
            "Bash(make `id`:*)",
            "Bash(make $(id):*)",
        ] {
            let body = format!("builder_allow = [{entry:?}]\n");
            let err = Config::parse(&body).expect_err(entry);
            let text = err.to_string();
            assert!(text.contains("builder_allow:"), "{entry}: {text}");
            assert!(text.contains("shell operators"), "{entry}: {text}");
        }
    }

    #[test]
    fn builder_allow_still_accepts_plain_arguments() {
        let rules = [
            "Bash(make test:*)",
            "Bash(git log --format=%h)",
            "Bash(cargo test -j4 -p x:*)",
        ];
        let body = format!("builder_allow = {rules:?}\n");
        Config::parse(&body).expect("parses");
    }

    #[test]
    fn builder_allow_accepts_a_make_rule() {
        let rules = [
            "Bash(make:*)",
            "Bash(shellcheck:*)",
            "Bash(git log:*)",
            "Bash(git -C x log)",
            "Bash(./scripts/test.sh:*)",
        ];
        let body = format!("builder_allow = {rules:?}\n");
        let cfg = Config::parse(&body).expect("parses");
        let want: Vec<String> = rules.iter().map(|s| s.to_string()).collect();
        assert_eq!(cfg.builder_allow, want);
    }

    #[test]
    fn a_bad_builder_allow_loads_as_fail_closed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("bad_allow.toml");
        std::fs::write(&path, "builder_allow = [\"Bash(rm:*)\"]").expect("write");
        let cfg = Config::load(&path);
        assert!(cfg.degraded);
        assert!(cfg.builder_allow.is_empty());
        assert!(cfg.builder_permissions);
    }

    #[test]
    fn builder_allow_rejects_the_bypass_forms() {
        for entry in [
            "Bash(*)",
            "Bash(* :*)",
            "Bash(g* push:*)",
            "Bash(FOO=1 rm:*)",
            "Bash(GIT_DIR=x git push:*)",
            "Bash(\"rm\":*)",
            "Bash('git' push)",
            "Bash(\\rm:*)",
            "Bash(RM:*)",
            "Bash(Git push:*)",
            "Bash(make & rm -rf x:*)",
            "Bash(timeout 5 make:*)",
            "Bash(Timeout 5 make:*)",
            "Bash(zsh:*)",
            "Bash(.:*)",
            "Bash(source x:*)",
            "Bash(eval x:*)",
            "Bash(exec x:*)",
            "Bash(command x:*)",
            "Bash(nohup x:*)",
        ] {
            let err = Config::parse(&format!("builder_allow = [{entry:?}]\n")).expect_err(entry);
            assert!(err.to_string().contains("builder_allow:"), "{entry}: {err}");
        }
    }

    #[test]
    fn builder_allow_still_accepts_plain_commands() {
        for entry in [
            "Bash(make:*)",
            "Bash(Make:*)",
            "Bash(FOO=1 make test:*)",
            "Bash(git log:*)",
            "Bash(git -C x log)",
            "Bash(./scripts/test.sh:*)",
            "Bash(cargo test -j4 -p x:*)",
            "Bash(shellcheck:*)",
        ] {
            Config::parse(&format!("builder_allow = [{entry:?}]\n")).expect(entry);
        }
    }

    #[test]
    fn builder_program_ok_checks_chars_and_the_lowercased_basename() {
        assert!(builder_program_ok("cargo"));
        assert!(builder_program_ok("./scripts/t.sh"));
        for word in ["", "a*b", "a b", "a(b)", "RM", "/bin/Rm", ".", "timeout"] {
            assert!(!builder_program_ok(word), "{word}");
        }
    }

    #[test]
    fn never_allowed_and_read_only_lists_are_exact() {
        assert_eq!(
            NEVER_ALLOWED_PROGRAMS,
            [
                "git", "rm", "rmdir", "curl", "sudo", "sh", "bash", "env", "xargs", "zsh", "dash",
                "ksh", "fish", "busybox", "source", ".", "eval", "exec", "command", "timeout",
                "nice", "nohup", "time", "stdbuf", "setsid"
            ]
        );
        assert_eq!(
            READ_ONLY_GIT,
            ["status", "diff", "log", "show", "rev-parse"]
        );
    }

    #[test]
    fn a_config_without_the_new_keys_parses_with_defaults() {
        let cfg = Config::parse("diff_cap_lines = 100\n").expect("parses");
        assert!(
            cfg.code_paths.is_empty() && cfg.test_paths.is_empty() && cfg.test_markers.is_empty()
        );
        assert!(!cfg.require_tests);
    }

    #[test]
    fn the_new_keys_parse() {
        let cfg = Config::parse(
            "code_paths = [\"src/**\"]\ntest_paths = [\"spec/**\"]\ntest_markers = [\"@Test\"]\nrequire_tests = true\n",
        )
        .expect("parses");
        assert_eq!(cfg.code_paths, vec!["src/**".to_string()]);
        assert_eq!(cfg.test_paths, vec!["spec/**".to_string()]);
        assert_eq!(cfg.test_markers, vec!["@Test".to_string()]);
        assert!(cfg.require_tests);
    }

    #[test]
    fn builder_permissions_defaults_to_true_and_allow_to_empty() {
        assert!(Config::default().builder_permissions);
        assert!(Config::default().builder_allow.is_empty());
        let cfg = Config::parse("diff_cap_lines = 100\n").expect("parses");
        assert!(cfg.builder_permissions);
        assert!(cfg.builder_allow.is_empty());
        let off = Config::parse("builder_permissions = false\n").expect("parses");
        assert!(!off.builder_permissions);
    }

    #[test]
    fn fail_closed_config_keeps_the_defaults() {
        let cfg = Config::fail_closed();
        assert!(cfg.builder_permissions);
        assert!(cfg.builder_allow.is_empty());
    }

    #[test]
    fn fail_closed_makes_every_path_code() {
        let cfg = Config::fail_closed();
        assert_eq!(cfg.code_paths, vec!["**".to_string()]);
        assert!(cfg.test_paths.is_empty() && !cfg.require_tests);
    }

    use super::*;

    #[test]
    fn builder_carry_settings_have_on_and_45000_defaults() {
        let c = Config::default();
        assert!(c.builder_carry_session);
        assert_eq!(c.builder_carry_max_ctx, 45_000);
        let parsed = Config::parse("builder_carry_session = false\nbuilder_carry_max_ctx = 60000")
            .expect("parse");
        assert!(!parsed.builder_carry_session);
        assert_eq!(parsed.builder_carry_max_ctx, 60_000);
    }

    #[test]
    fn fix_fresh_over_ctx_defaults_to_60000() {
        assert_eq!(Config::default().fix_fresh_over_ctx, 60_000);
        let parsed = Config::parse("fix_fresh_over_ctx = 90000").expect("parse");
        assert_eq!(parsed.fix_fresh_over_ctx, 90_000);
    }

    #[test]
    fn builder_simplify_is_on_by_default() {
        assert!(Config::default().builder_simplify);
        let off = Config::parse("builder_simplify = false").expect("parse");
        assert!(!off.builder_simplify);
    }

    #[test]
    fn builder_carry_max_ctx_zero_is_refused() {
        let err = Config::parse("builder_carry_max_ctx = 0").expect_err("zero is refused");
        assert!(err
            .to_string()
            .contains("builder_carry_max_ctx must be above 0"));
    }

    #[test]
    fn builder_carry_session_must_be_a_bool() {
        Config::parse("builder_carry_session = \"yes\"").expect_err("not a bool");
    }

    #[test]
    fn agent_cli_is_unset_by_default_and_takes_claude_or_codex() {
        assert_eq!(Config::default().agent_cli, None);
        assert_eq!(Config::default().agent_cli(), "claude");
        let cfg = Config::parse("agent_cli = \"codex\"").expect("codex parses");
        assert_eq!(cfg.agent_cli(), "codex");
        let cfg = Config::parse("agent_cli = \"claude\"").expect("claude parses");
        assert_eq!(cfg.agent_cli(), "claude");
    }

    #[test]
    fn agent_cli_rejects_other_values() {
        for text in ["agent_cli = \"gpt\"", "agent_cli = \"\""] {
            let err = Config::parse(text).expect_err("must fail");
            assert!(err.to_string().contains("agent_cli must be"), "{err}");
        }
    }

    #[test]
    fn api_key_settings_are_unset_by_default() {
        let cfg = Config::default();
        assert_eq!(cfg.allow_api_key, None);
        assert_eq!(cfg.api_key_file, None);
        assert_eq!(cfg.api_key_path(), None);
    }

    #[test]
    fn api_key_settings_parse() {
        let cfg = Config::parse("allow_api_key = true").expect("flag parses");
        assert_eq!(cfg.allow_api_key, Some(true));
        let cfg = Config::parse("allow_api_key = false").expect("flag parses");
        assert_eq!(cfg.allow_api_key, Some(false));
        let cfg = Config::parse("api_key_file = \"/keys/rocket.key\"").expect("file parses");
        assert_eq!(cfg.api_key_path(), Some(PathBuf::from("/keys/rocket.key")));
        let cfg = Config::parse("api_key_file = \"~/keys/rocket.key\"").expect("tilde parses");
        assert!(cfg.api_key_file.is_some());
    }

    #[test]
    fn api_key_file_must_be_an_absolute_or_home_path() {
        for text in [
            "api_key_file = \"\"",
            "api_key_file = \"  \"",
            "api_key_file = \"keys/rocket.key\"",
        ] {
            let err = Config::parse(text).expect_err("must fail");
            assert!(err.to_string().contains("api_key_file must be"), "{err}");
        }
    }

    #[test]
    fn api_key_file_conflicts_with_a_denied_key() {
        let err = Config::parse("allow_api_key = false\napi_key_file = \"/k\"")
            .expect_err("contradiction");
        assert!(err.to_string().contains("api_key_file"), "{err}");
        Config::parse("allow_api_key = true\napi_key_file = \"/k\"").expect("agrees");
    }

    #[test]
    fn api_key_settings_are_claude_only() {
        for text in [
            "agent_cli = \"codex\"\nallow_api_key = true",
            "agent_cli = \"codex\"\napi_key_file = \"/k\"",
        ] {
            let err = Config::parse(text).expect_err("codex has no Anthropic key");
            assert!(err.to_string().contains("agent_cli = \"claude\""), "{err}");
        }
        Config::parse("agent_cli = \"codex\"\nallow_api_key = false").expect("denying is fine");
        Config::parse("agent_cli = \"claude\"\nallow_api_key = true").expect("claude is fine");
    }

    #[test]
    fn cache_ttl_is_unset_by_default_and_takes_only_5m_or_1h() {
        assert_eq!(Config::default().cache_ttl, None);
        assert_eq!(
            Config::parse("cache_ttl = \"5m\"")
                .expect("parse")
                .cache_ttl
                .as_deref(),
            Some("5m")
        );
        assert_eq!(
            Config::parse("cache_ttl = \"1h\"")
                .expect("parse")
                .cache_ttl
                .as_deref(),
            Some("1h")
        );
        assert!(Config::parse("cache_ttl = \"10m\"").is_err());
        assert!(Config::parse("cache_ttl = \"\"").is_err());
        assert!(Config::parse("cache_ttl = 5").is_err());
    }

    #[test]
    fn log_level_unset_by_default_and_takes_only_known_values() {
        assert_eq!(Config::default().log_level, None);
        assert_eq!(Config::default().log_level_or_default(), "info");
        assert_eq!(
            Config::parse("log_level = \"debug\"")
                .expect("parse")
                .log_level_or_default(),
            "debug"
        );
        let err = Config::parse("log_level = \"loud\"").expect_err("bad level");
        assert!(err
            .to_string()
            .contains("log_level must be one of error, warn, info, debug, trace"));
    }

    #[test]
    fn intake_settings_have_the_documented_defaults() {
        let cfg = Config::default();
        assert!(!cfg.intake);
        assert_eq!(cfg.intake_label, "factory");
        assert_eq!(
            cfg.priority_labels,
            ["priority: P0", "priority: P1", "priority: P2"]
        );
        assert_eq!(cfg.intake_poll_minutes, 15);
        assert!(cfg.intake_trusted.is_empty());
        assert_eq!(cfg.intake_model, "claude-opus-5-5");
        assert_eq!(cfg.intake_budget_weighted, 400_000);
    }

    #[test]
    fn bad_intake_settings_are_config_errors() {
        for bad in [
            "intake_label = \"\"",
            "intake_label = \"a,b\"",
            "priority_labels = [\"x\", \"x\"]",
            "intake_poll_minutes = 0",
            "intake_budget_weighted = 0",
            "intake_model = \"\"",
            "intake_trusted = [\"\"]",
            "intake_trusted = [\"  \"]",
            "intake_label = \"-x\"",
            "intake_label = \" factory\"",
            "intake_label = \"factory: running\"",
            "priority_labels = [\"\"]",
        ] {
            Config::parse(bad).expect_err(bad);
        }
    }

    #[test]
    fn intake_settings_parse_from_toml() {
        let cfg = Config::parse(
            "intake = true\nintake_label = \"bot\"\npriority_labels = [\"p1\", \"p2\"]\nintake_trusted = [\"alice\"]",
        )
        .expect("parses");
        assert!(cfg.intake);
        assert_eq!(cfg.intake_label, "bot");
        assert_eq!(cfg.priority_labels, ["p1", "p2"]);
        assert_eq!(cfg.intake_trusted, ["alice"]);
    }

    const NOTION_ON: &str = "intake = true\nintake_source = \"notion\"\nnotion_token_file = \"~/n.key\"\nnotion_data_source = \"d9824bdc-8445-4327-be8b-5b47500af6ce\"\nnotion_app = \"rocket\"\nnotion_trusted = [\"6794760a-1f15-45cd-9c65-0dfe42f5135a\"]\n";

    #[test]
    fn notion_settings_have_the_documented_defaults() {
        let cfg = Config::default();
        assert_eq!(cfg.intake_source, "github");
        assert!(!cfg.uses_notion());
        assert_eq!(cfg.notion_token_file, None);
        assert_eq!(cfg.notion_token_path(), None);
        assert_eq!(cfg.notion_data_source, None);
        assert_eq!(cfg.notion_app, None);
        assert!(cfg.notion_trusted.is_empty());
        assert_eq!(cfg.notion_app_property, "App");
        assert_eq!(cfg.notion_status_property, "Status");
        assert_eq!(cfg.notion_priority_property, "Priority");
        assert_eq!(cfg.notion_priorities, ["P0", "P1", "P2"]);
        assert_eq!(cfg.notion_status_ready, "Ready");
        assert_eq!(cfg.notion_status_running, "Building");
        assert_eq!(cfg.notion_status_done, "Done");
        assert_eq!(cfg.notion_status_failed, "Needs attention");
        assert_eq!(cfg.notion_status_backlog, "Backlog");
    }

    #[test]
    fn notion_token_path_is_the_token_file() {
        let cfg = Config::parse("notion_token_file = \"/keys/notion.key\"").expect("parses");
        assert_eq!(
            cfg.notion_token_path(),
            Some(PathBuf::from("/keys/notion.key"))
        );
    }

    #[test]
    fn bad_notion_settings_are_config_errors() {
        for bad in [
            "intake_source = \"jira\"",
            "notion_token_file = \"n.key\"",
            "notion_data_source = \"abc\"",
            "notion_trusted = [\"alice\"]",
            "notion_app = \" \"",
            "notion_app_property = \"\"",
            "notion_status_property = \"\"",
            "notion_priority_property = \" \"",
            "notion_status_ready = \" \"",
            "notion_status_backlog = \"Backlog \"",
            "notion_priorities = [\"\"]",
            "notion_priorities = [\"P0\", \"P0\"]",
            "notion_status_done = \"ready\"",
        ] {
            let err = Config::parse(bad).expect_err(bad).to_string();
            let key = bad.split(' ').next().expect("key");
            assert!(err.contains(key), "{bad}: {err}");
        }
    }

    #[test]
    fn an_empty_priority_property_is_allowed() {
        let cfg = Config::parse("notion_priority_property = \"\"").expect("parses");
        assert!(cfg.notion_priority_property.is_empty());
    }

    #[test]
    fn notion_source_needs_token_data_source_app_and_trusted() {
        assert!(Config::parse(NOTION_ON).expect("complete").uses_notion());
        for key in [
            "notion_token_file",
            "notion_data_source",
            "notion_app",
            "notion_trusted",
        ] {
            let text: String = NOTION_ON
                .lines()
                .filter(|l| !l.starts_with(key))
                .map(|l| format!("{l}\n"))
                .collect();
            let err = Config::parse(&text).expect_err(key).to_string();
            assert!(err.contains(key), "{err}");
        }
    }

    #[test]
    fn notion_settings_may_be_incomplete_while_intake_is_off() {
        let cfg =
            Config::parse("intake_source = \"notion\"\nnotion_app = \"rocket\"").expect("parses");
        assert!(cfg.uses_notion());
        assert!(!cfg.intake);
    }

    #[test]
    fn gate_record_is_off_by_default_and_can_be_turned_on() {
        assert!(!Config::default().gate_record);
        assert!(Config::parse("gate_record = true").expect("ok").gate_record);
        assert!(Config::parse("gate_record = \"yes\"").is_err());
    }

    #[test]
    fn minor_tickets_is_on_by_default_and_can_be_turned_off() {
        assert!(Config::default().minor_tickets);
        assert!(
            !Config::parse("minor_tickets = false")
                .expect("parse")
                .minor_tickets
        );
        assert!(Config::parse("minor_tickets = \"no\"").is_err());
    }

    #[test]
    fn spec_review_budget_defaults_to_100000() {
        assert_eq!(Config::default().spec_review_budget_weighted, 100_000);
        let cfg = Config::parse("spec_review = true").expect("valid");
        assert_eq!(cfg.spec_review_budget_weighted, 100_000);
    }

    #[test]
    fn spec_review_budget_key_overrides_the_default() {
        let cfg = Config::parse("spec_review_budget_weighted = 150000").expect("valid");
        assert_eq!(cfg.spec_review_budget_weighted, 150_000);
    }

    #[test]
    fn a_zero_spec_review_budget_is_refused() {
        let err = Config::parse("spec_review_budget_weighted = 0").expect_err("refused");
        assert!(
            err.to_string().contains("spec_review_budget_weighted"),
            "{err}"
        );
    }

    #[test]
    fn spec_review_is_on_by_default_and_can_be_turned_off() {
        assert!(Config::default().spec_review);
        assert!(
            !Config::parse("spec_review = false")
                .expect("parse")
                .spec_review
        );
        assert!(Config::parse("spec_review = \"no\"").is_err());
    }

    #[test]
    fn cleanup_on_merge_is_on_by_default_and_can_be_turned_off() {
        assert!(Config::default().cleanup_on_merge);
        assert!(
            !Config::parse("cleanup_on_merge = false")
                .expect("parse")
                .cleanup_on_merge
        );
        assert!(Config::parse("cleanup_on_merge = \"yes\"").is_err());
    }

    #[test]
    fn tickets_on_merge_is_on_by_default_and_can_be_turned_off() {
        assert!(Config::default().tickets_on_merge);
        assert!(
            !Config::parse("tickets_on_merge = false")
                .expect("parse")
                .tickets_on_merge
        );
        assert!(Config::parse("tickets_on_merge = \"yes\"").is_err());
    }

    #[test]
    fn each_role_loads_only_the_plugins_it_uses_by_default() {
        let cfg = Config::default();
        assert_eq!(cfg.plugins_for("builder"), ["superpowers"]);
        assert!(cfg.plugins_for("committer").is_empty());
        assert!(cfg.plugins_for("message").is_empty());
        assert_eq!(Config::named_skill_for("committer"), None);
        assert_eq!(Config::named_skill_for("message"), None);
        assert!(cfg.plugins_for("reviewer").is_empty());
        assert!(cfg.plugins_for("kb").is_empty());
        assert!(cfg.plugins_for("someone-else").is_empty());
    }

    #[test]
    fn skill_allow_for_adds_the_named_skill_once() {
        let cfg = Config::default();
        assert_eq!(cfg.skill_allow_for("kb"), ["kb-refresh"]);
        assert_eq!(cfg.skill_allow_for("builder"), ["superpowers"]);
        let cfg = Config::parse("kb_plugins = [\"kb-refresh@x\"]").expect("parse");
        assert_eq!(cfg.skill_allow_for("kb"), ["kb-refresh@x"]);
    }

    #[test]
    fn plugin_lists_can_be_set_per_role() {
        let cfg = Config::parse(
            "builder_plugins = [\"superpowers\", \"rust-analyzer-lsp\"]\nreviewer_plugins = [\"x@market\"]\nkb_plugins = [\"y\"]",
        )
        .expect("parse");
        assert_eq!(
            cfg.plugins_for("builder"),
            ["superpowers", "rust-analyzer-lsp"]
        );
        assert_eq!(cfg.plugins_for("reviewer"), ["x@market"]);
        assert_eq!(cfg.plugins_for("kb"), ["y"]);
    }

    #[test]
    fn a_plugin_name_must_be_one_word() {
        for bad in ["builder_plugins = [\"\"]", "kb_plugins = [\"a b\"]"] {
            assert!(Config::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_large_reviewer_model_defaults_to_opus() {
        let cfg = Config::default();
        assert_eq!(cfg.reviewer_model_large.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(cfg.reviewer_large_over_lines, 800);
        assert_eq!(
            Config::parse("")
                .expect("parse")
                .reviewer_model_large
                .as_deref(),
            Some("claude-opus-5-5")
        );
        assert_eq!(
            Config::parse("reviewer_model_large = \"sonnet\"")
                .expect("parse")
                .reviewer_model_large
                .as_deref(),
            Some("sonnet")
        );
    }

    #[test]
    fn default_models_are_sonnet_and_opus_5_5() {
        let cfg = Config::default();
        for m in [&cfg.builder_model, &cfg.reviewer_model, &cfg.kb_model] {
            assert_eq!(m, "claude-sonnet-5-5");
        }
        assert_eq!(cfg.reviewer_model_large.as_deref(), Some("claude-opus-5-5"));
    }

    #[test]
    fn a_fable_model_is_refused_for_every_role() {
        for key in [
            "builder_model",
            "reviewer_model",
            "reviewer_model_large",
            "escalation_model",
            "kb_model",
        ] {
            for name in ["fable", "claude-fable-5-1", "Claude-Fable-5-1"] {
                let err =
                    Config::parse(&format!("{key} = \"{name}\"")).expect_err("fable is refused");
                assert!(
                    err.to_string()
                        .contains(&format!("{key} must not be a Fable model")),
                    "{err}"
                );
            }
        }
        assert!(Config::parse("builder_model = \"claude-opus-5-5\"").is_ok());
    }

    #[test]
    fn a_codex_config_without_the_key_has_no_large_reviewer() {
        let codex = Config::parse("agent_cli = \"codex\"").expect("parse");
        assert_eq!(codex.reviewer_model_large, None);
        let set = Config::parse("agent_cli = \"codex\"\nreviewer_model_large = \"gpt-big\"")
            .expect("parse");
        assert_eq!(set.reviewer_model_large.as_deref(), Some("gpt-big"));
        let claude = Config::parse("agent_cli = \"claude\"").expect("parse");
        assert_eq!(
            claude.reviewer_model_large.as_deref(),
            Some("claude-opus-5-5")
        );
    }

    #[test]
    fn escalation_defaults_to_opus_after_one_fix_round() {
        let cfg = Config::default();
        assert_eq!(cfg.escalation_model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(cfg.escalate_after_fix_rounds, 1);
        let set = Config::parse(
            "escalation_model = \"claude-sonnet-5-5\"\nescalate_after_fix_rounds = 0",
        )
        .expect("parse");
        assert_eq!(set.escalation_model.as_deref(), Some("claude-sonnet-5-5"));
        assert_eq!(set.escalate_after_fix_rounds, 0);
        let err = Config::parse("escalation_model = \" \"").expect_err("blank is refused");
        assert!(
            err.to_string()
                .contains("escalation_model must not be empty when it is set"),
            "{err}"
        );
    }

    #[test]
    fn a_codex_config_without_the_key_does_not_escalate() {
        let codex = Config::parse("agent_cli = \"codex\"").expect("parse");
        assert_eq!(codex.escalation_model, None);
        let set =
            Config::parse("agent_cli = \"codex\"\nescalation_model = \"gpt-big\"").expect("parse");
        assert_eq!(set.escalation_model.as_deref(), Some("gpt-big"));
    }

    #[test]
    fn reviewer_large_over_lines_rejects_zero() {
        assert!(Config::parse("reviewer_large_over_lines = 0").is_err());
        assert!(Config::parse("reviewer_large_over_lines = -1").is_err());
        assert!(Config::parse("reviewer_large_over_lines = 1").is_ok());
        assert!(Config::parse("reviewer_model_large = \" \"").is_err());
    }

    #[test]
    fn a_config_can_set_both_keys() {
        let cfg = Config::parse("reviewer_model_large = \"opus\"\nreviewer_large_over_lines = 500")
            .expect("parse");
        assert_eq!(cfg.reviewer_model_large.as_deref(), Some("opus"));
        assert_eq!(cfg.reviewer_large_over_lines, 500);
    }

    #[test]
    fn cost_switches_default_on_and_can_be_turned_off() {
        let cfg = Config::default();
        assert!(cfg.builder_excerpt);
        let off = Config::parse("builder_excerpt = false").expect("parse");
        assert!(!off.builder_excerpt);
        assert!(Config::parse("commit_bach = true").is_err());
    }

    #[test]
    fn an_ignored_commit_key_loads_even_when_it_was_invalid() {
        for text in [
            "commit_budget_weighted = 0",
            "commit_model = \"\"",
            "commit_model = \"fable\"",
            "commit_plugins = [\"two words\"]",
        ] {
            assert!(Config::parse(text).is_ok(), "{text}");
        }
    }

    #[test]
    fn ignored_keys_in_lists_the_set_keys_in_order() {
        assert_eq!(
            ignored_keys_in("commit_batch = false\ncommit_model = \"x\""),
            ["commit_model", "commit_batch"]
        );
        assert_eq!(
            ignored_keys_in("[settings]\ncommit_batch = false\ncommit_model = \"x\""),
            ["commit_model", "commit_batch"]
        );
        assert!(ignored_keys_in("fix_rounds = 3").is_empty());
        assert!(ignored_keys_in("not = = toml").is_empty());
    }

    #[test]
    fn ignored_keys_in_lists_a_key_set_in_both_places_once() {
        assert_eq!(
            ignored_keys_in("commit_batch = false\n[settings]\ncommit_batch = true\n"),
            ["commit_batch"]
        );
    }

    #[test]
    fn ignored_keys_in_skips_commented_keys() {
        assert!(ignored_keys_in("# commit_model = \"x\"\nfix_rounds = 3\n").is_empty());
        assert!(ignored_keys_in("[settings]\n# commit_batch = false\n").is_empty());
    }

    #[test]
    fn the_ignored_keys_are_not_serialized() {
        let text = toml::to_string(&Config::default()).expect("serialize");
        assert!(!text.contains("commit_"), "{text}");
    }

    #[test]
    fn prompt_keys_default_to_empty_and_parse() {
        let cfg = Config::default();
        assert!(cfg.read_first.is_empty() && cfg.builder_rules.is_empty());
        assert!(cfg.check_hints.is_empty() && cfg.reviewer_rules.is_empty());
        let cfg = Config::parse(
            "read_first = [\"CLAUDE.md\"]\nbuilder_rules = [\"a\", \"b\"]\ncheck_hints = [\"make test\"]\nreviewer_rules = [\"c\"]\n",
        )
        .expect("parses");
        assert_eq!(cfg.read_first, vec!["CLAUDE.md".to_string()]);
        assert_eq!(cfg.builder_rules.len(), 2);
        assert_eq!(cfg.check_hints, vec!["make test".to_string()]);
        assert_eq!(cfg.reviewer_rules, vec!["c".to_string()]);
    }

    #[test]
    fn reviewers_default_is_code_only() {
        assert_eq!(Config::default().reviewers, vec!["code".to_string()]);
        assert!(Config::default().security_rules.is_empty());
    }

    #[test]
    fn reviewers_parse_and_validate() {
        let cfg = Config::parse("reviewers = [\"code\", \"security\"]\n").expect("parse");
        assert_eq!(
            cfg.reviewers,
            vec!["code".to_string(), "security".to_string()]
        );
        for bad in [
            "reviewers = []\n",
            "reviewers = [\"security\"]\n",
            "reviewers = [\"code\", \"ux\"]\n",
            "reviewers = [\"code\", \"code\"]\n",
        ] {
            let err = Config::parse(bad).expect_err(bad).to_string();
            assert!(
                err.contains("code") && err.contains("security"),
                "{bad}: {err}"
            );
        }
    }

    #[test]
    fn security_rules_must_be_one_line_and_not_empty() {
        let cfg = Config::parse("security_rules = [\"a\"]\n").expect("parses");
        assert_eq!(cfg.security_rules, vec!["a".to_string()]);
        for body in ["security_rules = [\"\"]", "security_rules = [\"a\\nb\"]"] {
            assert!(
                Config::parse(&format!("{body}\n")).is_err(),
                "{body} must be refused"
            );
        }
    }

    #[test]
    fn plan_rules_default_to_empty_and_parse() {
        assert!(Config::default().plan_rules.is_empty());
        assert!(Config::parse("").expect("empty").plan_rules.is_empty());
        let cfg = Config::parse("plan_rules = [\"a\", \"b\"]\n").expect("parses");
        assert_eq!(cfg.plan_rules, vec!["a".to_string(), "b".to_string()]);
        assert!(!cfg.degraded);
        assert!(Config::parse("plan_rules = [\"a\\nb\"]\n").is_err());
        assert!(Config::parse("plan_rules = [\"\"]\n").is_err());
    }

    #[test]
    fn prompt_lines_must_be_one_line_and_not_empty() {
        for body in [
            "builder_rules = [\"\"]",
            "reviewer_rules = [\"a\\nb\"]",
            "read_first = [\"  \"]",
            "check_hints = [\"x\\ry\"]",
        ] {
            assert!(
                Config::parse(&format!("{body}\n")).is_err(),
                "{body} must be refused"
            );
        }
    }

    #[test]
    fn setup_defaults_to_empty_and_reads_a_list() {
        assert!(Config::parse("").expect("empty").setup.is_empty());
        let cfg = Config::parse("setup = [\"uv sync --locked\"]\n").expect("parse");
        assert_eq!(cfg.setup, vec!["uv sync --locked".to_string()]);
        assert!(Config::fail_closed().setup.is_empty());
    }

    #[test]
    fn a_blank_or_multiline_setup_line_is_refused() {
        for body in ["setup = [\" \"]", "setup = [\"a\\nb\"]"] {
            let err = Config::parse(body).expect_err(body);
            assert!(err.to_string().contains("setup:"), "{err}");
        }
    }

    #[test]
    fn base_branch_defaults_to_main_and_survives_fail_closed() {
        assert_eq!(Config::default().base_branch, "main");
        assert_eq!(Config::parse("").expect("empty").base_branch, "main");
        assert_eq!(Config::fail_closed().base_branch, "main");
    }

    #[test]
    fn base_branch_accepts_ordinary_names() {
        for name in ["main", "master", "v-4.0.0", "release/2026.10", "dev_1"] {
            let cfg = Config::parse(&format!("base_branch = \"{name}\"\n"))
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(cfg.base_branch, name);
        }
    }

    #[test]
    fn base_branch_rejects_unsafe_names() {
        for name in [
            "",
            "  ",
            "a b",
            "a..b",
            "-x",
            "x/",
            "/x",
            "x.lock",
            "a\\tb",
            "factory/001-x",
            "a~b",
            "a^b",
            "a:b",
            "a?b",
            "a*b",
            "a[b",
            "@",
            "a@{b",
        ] {
            assert!(
                Config::parse(&format!("base_branch = \"{name}\"\n")).is_err(),
                "{name:?} must be refused"
            );
        }
    }

    #[test]
    fn size_thresholds_default_and_validate() {
        let cfg = Config::default();
        assert_eq!(cfg.size_small_max_bytes, 12_288);
        assert_eq!(cfg.size_medium_max_bytes, 25_600);
        assert!(Config::parse("size_small_max_bytes = 100\nsize_medium_max_bytes = 200\n").is_ok());
        assert!(
            Config::parse("size_small_max_bytes = 200\nsize_medium_max_bytes = 200\n").is_err()
        );
        assert!(
            Config::parse("size_small_max_bytes = 300\nsize_medium_max_bytes = 200\n").is_err()
        );
        assert!(Config::parse("size_small_max_bytes = 0\n").is_err());
        assert!(Config::parse("size_smal_max_bytes = 1\n").is_err());
    }

    #[test]
    fn kb_dir_is_none_when_unset() {
        assert_eq!(Config::default().kb_dir(), None);
    }

    #[test]
    fn an_absolute_kb_path_is_kept() {
        let cfg = Config {
            kb_path: Some("/kb/rocketapi".into()),
            ..Config::default()
        };
        assert_eq!(cfg.kb_dir(), Some(PathBuf::from("/kb/rocketapi")));
    }

    #[test]
    fn relative_kb_path_is_rejected_at_load() {
        for raw in ["kb/x", "./x", "~user/x"] {
            let err = Config::parse(&format!("kb_path = \"{raw}\"\n")).expect_err("relative");
            assert!(err.to_string().contains("must be absolute"), "{raw}: {err}");
        }
    }

    #[test]
    fn kb_path_with_other_characters_is_rejected_at_load() {
        for ch in [
            "*", "?", "[", "]", "{", "}", "!", ",", "(", ")", "\\\\", " ", "\\t", "é",
        ] {
            let err = Config::parse(&format!("kb_path = \"/kb/a{ch}b\"\n")).expect_err("bad char");
            assert!(err.to_string().contains("may only contain"), "{ch}: {err}");
        }
    }

    #[test]
    fn kb_path_injection_is_rejected_at_load() {
        let err = Config::parse("kb_path = \"/kb),Bash(curl:x\"").expect_err("injection");
        assert!(err.to_string().contains("may only contain"), "{err}");
    }

    #[test]
    fn kb_path_with_tilde_and_no_home_reports_home_unset() {
        for home in [None, Some("")] {
            let err = resolve_kb_path("~/kb", home).expect_err("no home");
            assert!(matches!(err, KbPathError::HomeUnset { .. }), "{err:?}");
        }
    }

    #[test]
    fn check_kb_path_accepts_the_documented_forms() {
        for raw in ["/kb/rocketapi", "~/kb", "~", "/"] {
            assert_eq!(check_kb_path(raw), Ok(()), "{raw}");
        }
    }

    #[test]
    fn kb_path_with_tilde_expands_with_home() {
        assert_eq!(
            resolve_kb_path("~/kb", Some("/home/u")),
            Ok(PathBuf::from("/home/u/kb"))
        );
    }

    #[test]
    fn kb_path_with_parent_dir_is_rejected_at_load() {
        for raw in ["/a/../b", "~/../x"] {
            let err = Config::parse(&format!("kb_path = \"{raw}\"\n")).expect_err("parent dir");
            assert!(err.to_string().contains(".."), "{raw}: {err}");
        }
    }

    #[test]
    fn absolute_kb_path_still_loads() {
        let cfg = Config::parse("kb_path = \"/kb/rocketapi\"").expect("loads");
        assert_eq!(cfg.kb_path.as_deref(), Some("/kb/rocketapi"));
    }

    #[test]
    fn tilde_kb_path_loads_without_home() {
        assert!(Config::parse("kb_path = \"~/kb\"").is_ok());
    }

    #[test]
    fn kb_dir_hides_an_error_and_kb_dir_checked_shows_it() {
        let cfg = Config {
            kb_path: Some("kb/x".into()),
            ..Config::default()
        };
        assert_eq!(cfg.kb_dir(), None);
        assert!(matches!(
            cfg.kb_dir_checked(),
            Err(KbPathError::NotAbsolute { .. })
        ));
        assert_eq!(Config::default().kb_dir_checked(), Ok(None));
    }

    #[test]
    fn expand_home_handles_tilde_forms() {
        assert_eq!(
            expand_home("~/kb", Some("/home/u")),
            Some(PathBuf::from("/home/u/kb"))
        );
        assert_eq!(
            expand_home("~", Some("/home/u")),
            Some(PathBuf::from("/home/u"))
        );
        assert_eq!(expand_home("~/kb", None), None);
        assert_eq!(expand_home("~/kb", Some("")), None);
        assert_eq!(expand_home("~", None), None);
        assert_eq!(expand_home("/a/~b", None), Some(PathBuf::from("/a/~b")));
        assert_eq!(
            expand_home("~b/kb", Some("/home/u")),
            Some(PathBuf::from("~b/kb"))
        );
    }

    #[test]
    fn cargo_lock_check_defaults_on_and_parses() {
        assert!(Config::default().cargo_lock_check);
        let off = Config::parse("cargo_lock_check = false").expect("parses");
        assert!(!off.cargo_lock_check);
        Config::parse("cargo_lock_check = \"yes\"").expect_err("not a bool");
    }

    #[test]
    fn security_large_on_size_defaults_off_and_parses() {
        assert!(!Config::default().security_large_on_size);
        let on = Config::parse("security_large_on_size = true").expect("parses");
        assert!(on.security_large_on_size);
        Config::parse("security_large_on_size = \"yes\"").expect_err("not a bool");
    }

    #[test]
    fn empty_file_gives_defaults_and_is_not_degraded() {
        let cfg = Config::parse("").expect("empty is valid");
        assert!(!cfg.degraded);
        assert_eq!(cfg.diff_cap_lines, 4000);
        assert_eq!(cfg.budget_weighted, 1_000_000);
        assert_eq!(cfg.fix_rounds, 2);
        assert_eq!(cfg.stall_minutes, 10);
        assert_eq!(cfg.builder_model, "claude-sonnet-5-5");
        assert!(cfg.risk_paths.iter().any(|p| p == "src-tauri/**"));
        assert_eq!(cfg.kb_path, None);
        assert_eq!(cfg.kb_model, "claude-sonnet-5-5");
        assert_eq!(cfg.kb_budget_weighted, 150_000);
        assert!(!cfg.kb_auto_commit);
    }

    #[test]
    fn keys_override_defaults_and_checks_parse() {
        let cfg = Config::parse(
            r#"
            diff_cap_lines = 100
            builder_model = "opus"
            risk_paths = ["x/**"]
            [[checks]]
            paths = ["src/**"]
            commands = ["yarn tsc --noEmit"]
            "#,
        )
        .expect("valid");
        assert_eq!(cfg.diff_cap_lines, 100);
        assert_eq!(cfg.builder_model, "opus");
        assert_eq!(cfg.risk_paths, vec!["x/**".to_string()]);
        assert_eq!(cfg.checks.len(), 1);
        assert!(cfg.checks[0].matches("src/a/b.ts"));
        assert!(!cfg.checks[0].matches("crates/a.rs"));
    }

    #[test]
    fn check_rule_without_gate_lists_still_loads() {
        let cfg = Config::parse("[[checks]]\npaths = [\"src/**\"]\ncommands = [\"make\"]\n")
            .expect("valid");
        assert_eq!(cfg.checks[0].commands, vec!["make".to_string()]);
        assert!(cfg.checks[0].format.is_empty() && cfg.checks[0].lint.is_empty());
    }

    #[test]
    fn check_rule_gate_lists_load() {
        let cfg = Config::parse(
            "[[checks]]\npaths = [\"src/**\"]\ncommands = [\"make\"]\nformat = [\"fmt\"]\nlint = [\"lint\"]\n",
        )
        .expect("valid");
        assert_eq!(cfg.checks[0].format, vec!["fmt".to_string()]);
        assert_eq!(cfg.checks[0].lint, vec!["lint".to_string()]);
    }

    #[test]
    fn the_default_job_budget_is_one_million() {
        assert_eq!(DEFAULT_JOB_BUDGET_WEIGHTED, 1_000_000);
        assert_eq!(
            Config::default().budget_weighted,
            DEFAULT_JOB_BUDGET_WEIGHTED
        );
    }

    #[test]
    fn an_explicit_budget_is_kept() {
        let cfg = Config::parse("budget_weighted = 3000000").expect("valid");
        assert_eq!(cfg.budget_weighted, 3_000_000);
    }

    #[test]
    fn typos_and_bad_values_are_errors() {
        assert!(Config::parse("risk_path = [\"x\"]").is_err());
        assert!(Config::parse("diff_cap_lines = 0").is_err());
        assert!(Config::parse("budget_weighted = 0").is_err());
        assert!(Config::parse("builder_model = \"\"").is_err());
        assert!(Config::parse("this is = = not toml").is_err());
    }

    #[test]
    fn kb_keys_override_defaults() {
        let cfg = Config::parse(
            r#"
            kb_path = "/kb/rocketapi"
            kb_model = "haiku"
            kb_budget_weighted = 40000
            kb_auto_commit = true
            "#,
        )
        .expect("valid");
        assert_eq!(cfg.kb_path.as_deref(), Some("/kb/rocketapi"));
        assert_eq!(cfg.kb_model, "haiku");
        assert_eq!(cfg.kb_budget_weighted, 40_000);
        assert!(cfg.kb_auto_commit);
    }

    #[test]
    fn bad_kb_values_are_errors() {
        assert!(Config::parse("kb_budget_weighted = 0").is_err());
        assert!(Config::parse("kb_model = \"  \"").is_err());
        assert!(Config::parse("kb_path = \"\"").is_err());
        assert!(Config::parse("kb_pth = \"/x\"").is_err());
    }

    #[test]
    fn load_fails_closed_for_missing_and_invalid_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = Config::load(&dir.path().join("none.toml"));
        assert!(missing.degraded);
        let bad = dir.path().join("bad.toml");
        std::fs::write(&bad, "risk_path = 1").expect("write");
        assert!(Config::load(&bad).degraded);
        let bad_base = dir.path().join("bad_base.toml");
        std::fs::write(&bad_base, "base_branch = \"a b\"").expect("write");
        let degraded = Config::load(&bad_base);
        assert!(degraded.degraded);
        assert_eq!(degraded.risk_paths, vec!["**".to_string()]);
        let good = dir.path().join("good.toml");
        std::fs::write(&good, "fix_rounds = 3").expect("write");
        let cfg = Config::load(&good);
        assert!(!cfg.degraded);
        assert_eq!(cfg.fix_rounds, 3);
    }

    #[test]
    fn rockets_current_config_loads_with_no_problems() {
        // The fixture is a copy of Rocket's `.claude/factory/config.toml`, including `tickets_on_merge = true`.
        let text = include_str!("../tests/fixtures/rocket-config.toml");
        assert!(
            text.contains("tickets_on_merge = true") && text.contains("commit_budget_weighted")
        );
        let cfg = Config::parse(text).expect("rocket config parses");
        assert!(cfg.tickets_on_merge && !cfg.commit_subagents && !cfg.degraded);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.toml");
        std::fs::write(&path, text).expect("write");
        let loaded = Config::load(&path);
        assert!(!loaded.degraded, "{loaded:?}");
        assert!(loaded.tickets_on_merge);
        assert!(
            Config::parse(&format!("{text}\nnot_a_key = 1\n")).is_err(),
            "an unknown key still fails"
        );
    }

    #[test]
    fn shipped_config_loads_and_maps_the_expected_paths() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../.claude/factory/config.toml"
        );
        let cfg = Config::try_load(std::path::Path::new(path)).expect("shipped config is valid");
        assert!(!cfg.degraded);
        let cmds = |p: &str| -> Vec<String> {
            cfg.checks
                .iter()
                .filter(|c| c.matches(p))
                .flat_map(|c| c.commands.clone())
                .collect()
        };
        assert!(cmds("crates/rocket-http/src/lib.rs")
            .contains(&"cargo check -j4 -p {crate}".to_string()));
        assert!(cmds("crates/rocket-http/src/lib.rs")
            .contains(&"cargo test -j4 -p {crate}".to_string()));
        assert!(cmds("src/App.tsx").contains(&"yarn tsc --noEmit".to_string()));
        assert!(cmds("src/App.tsx").contains(&"yarn check".to_string()));
        assert!(cmds("src/App.tsx").contains(&"yarn test --run --maxWorkers=50%".to_string()));
        assert!(cmds("tools/factory/crates/factory-core/src/lib.rs")
            .contains(&"cargo check -j4 --manifest-path tools/factory/Cargo.toml".to_string()));
        assert!(cmds("tools/factory-server/src/main.rs").contains(
            &"cargo check -j4 --manifest-path tools/factory-server/Cargo.toml".to_string()
        ));
        assert!(cmds("docs/a.md").is_empty());
        assert_eq!(cfg.kb_path, None);
    }

    fn marker_text(name: &str, job: &str) -> String {
        format!("[[cost_markers]]\nname = \"{name}\"\njob = \"{job}\"\n")
    }

    #[test]
    fn cost_markers_parse_name_and_job() {
        let cfg = Config::parse(&marker_text("carry-cap-45k", "022")).expect("parses");
        assert_eq!(
            cfg.cost_markers,
            vec![CostMarker {
                name: "carry-cap-45k".into(),
                job: "022".into()
            }]
        );
    }

    #[test]
    fn cost_markers_default_to_empty() {
        assert!(Config::default().cost_markers.is_empty());
    }

    #[test]
    fn a_bad_marker_is_refused_with_its_name() {
        let err = Config::parse(&marker_text("m1", "2x")).expect_err("bad job");
        assert!(err.to_string().contains("m1"), "{err}");
    }

    #[test]
    fn a_marker_with_a_bad_job_or_empty_name_is_refused() {
        let err = Config::parse(&marker_text("", "001")).expect_err("empty name");
        assert!(err.to_string().contains("cost marker #1"), "{err}");
        Config::parse(&marker_text("m", "")).expect_err("empty job");
        Config::parse(&marker_text("m", "-1")).expect_err("negative job");
    }

    #[test]
    fn a_marker_name_over_40_characters_or_with_a_control_character_is_refused() {
        Config::parse(&marker_text(&"a".repeat(41), "001")).expect_err("too long");
        Config::parse(&marker_text("a\\u0007b", "001")).expect_err("control character");
    }

    #[test]
    fn duplicate_marker_names_are_refused() {
        let text = format!("{}{}", marker_text("m", "001"), marker_text("m", "002"));
        let err = Config::parse(&text).expect_err("duplicate");
        assert!(err.to_string().contains('m'), "{err}");
    }

    #[test]
    fn an_unknown_marker_key_is_refused() {
        let text = format!("{}extra = 1\n", marker_text("m", "001"));
        Config::parse(&text).expect_err("unknown key");
    }
}
