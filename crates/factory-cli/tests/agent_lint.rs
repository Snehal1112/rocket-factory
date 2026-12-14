//! Lint tests for the factory agent files, the /factory command and the cutover.
//! They read the repo files and pin the rules the driver relies on.

use factory_core::preset::PRESET_NAMES as PRESETS;
use std::fs;
use std::path::{Path, PathBuf};

type TestResult = Result<(), String>;

/// The repo-relative path of one agent file of a preset.
fn preset_agent(preset: &str, name: &str) -> String {
    format!("crates/factory-core/presets/{preset}/agents/{name}")
}

/// Walks up from the crate until a folder with `crates/factory-core/presets` is found.
fn repo_root() -> Result<PathBuf, String> {
    let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    loop {
        if dir.join("crates/factory-core/presets").is_dir() {
            return Ok(dir);
        }
        if !dir.pop() {
            return Err("repo root with crates/factory-core/presets not found".to_string());
        }
    }
}

fn read(rel: &str) -> Result<String, String> {
    let path = repo_root()?.join(rel);
    fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Parses the key and value lines between the two `---` markers.
fn frontmatter(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut lines = text.lines();
    if lines.next() != Some("---") {
        return Err("missing frontmatter".to_string());
    }
    let mut out = Vec::new();
    for line in lines {
        if line == "---" {
            return Ok(out);
        }
        if let Some((key, value)) = line.split_once(':') {
            out.push((key.trim().to_string(), value.trim().to_string()));
        }
    }
    Err("unterminated frontmatter".to_string())
}

fn fm_get<'a>(fm: &'a [(String, String)], key: &str) -> Option<&'a str> {
    fm.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn require_all(text: &str, label: &str, phrases: &[&str]) -> TestResult {
    let missing: Vec<&&str> = phrases.iter().filter(|p| !text.contains(**p)).collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("{label} is missing: {missing:?}"))
    }
}

fn forbid_all(text: &str, label: &str, phrases: &[&str]) -> TestResult {
    let found: Vec<&&str> = phrases.iter().filter(|p| text.contains(**p)).collect();
    if found.is_empty() {
        Ok(())
    } else {
        Err(format!("{label} must not contain: {found:?}"))
    }
}

fn has_line(text: &str, line: &str) -> bool {
    text.lines().any(|l| l == line)
}

fn check_max_turns(fm: &[(String, String)], label: &str) -> TestResult {
    let raw = fm_get(fm, "maxTurns").ok_or(format!("{label}: maxTurns missing"))?;
    let turns: u32 = raw
        .parse()
        .map_err(|_| format!("{label}: maxTurns not a number"))?;
    if (1..=400).contains(&turns) {
        Ok(())
    } else {
        Err(format!("{label}: maxTurns {turns} out of range"))
    }
}

fn check_description(fm: &[(String, String)], label: &str) -> TestResult {
    let desc = fm_get(fm, "description").ok_or(format!("{label}: description missing"))?;
    if desc.is_empty() || desc.contains(": ") {
        return Err(format!(
            "{label}: description empty or has a colon and space"
        ));
    }
    Ok(())
}

/// The sorted names of the files that start with `factory-` in a folder. A missing folder is empty.
fn factory_file_names(dir: &Path) -> Result<Vec<String>, String> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut names: Vec<String> = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let name = entry
            .map_err(|e| e.to_string())?
            .file_name()
            .to_string_lossy()
            .to_string();
        if name.starts_with("factory-") {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

#[test]
fn every_preset_ships_the_six_factory_agents() -> TestResult {
    let want = vec![
        "factory-builder.md".to_string(),
        "factory-code-reviewer.md".to_string(),
        "factory-intake-drafter.md".to_string(),
        "factory-kb-refresher.md".to_string(),
        "factory-security-reviewer.md".to_string(),
        "factory-spec-reviewer.md".to_string(),
    ];
    for preset in PRESETS {
        let dir = repo_root()?
            .join("crates/factory-core/presets")
            .join(preset)
            .join("agents");
        let names = factory_file_names(&dir)?;
        if names != want {
            return Err(format!(
                "preset {preset} factory agents are {names:?}, want {want:?}"
            ));
        }
    }
    Ok(())
}

#[test]
fn no_factory_agent_file_is_tracked_in_the_repo() -> TestResult {
    // Job worktrees hold git-excluded copies of the preset files, so the index is asked and not the disk.
    let repo = git2::Repository::discover(repo_root()?).map_err(|e| e.to_string())?;
    let index = repo.index().map_err(|e| e.to_string())?;
    let tracked: Vec<String> = index
        .iter()
        .map(|entry| String::from_utf8_lossy(&entry.path).to_string())
        .filter(|path| path.starts_with(".claude/agents/factory-") && path.ends_with(".md"))
        .collect();
    if tracked.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "the repo must track no factory agent file, found {tracked:?}"
        ))
    }
}

#[test]
fn builder_frontmatter_is_headless() -> TestResult {
    let text = read(&preset_agent("rust", "factory-builder.md"))?;
    let fm = frontmatter(&text)?;
    if fm_get(&fm, "name") != Some("factory-builder") {
        return Err("builder name is wrong".to_string());
    }
    for banned in ["isolation", "model", "tools"] {
        if fm_get(&fm, banned).is_some() {
            return Err(format!("builder frontmatter must not set {banned}"));
        }
    }
    check_description(&fm, "builder")?;
    check_max_turns(&fm, "builder")
}

#[test]
fn builder_body_pins_the_rules() -> TestResult {
    let text = read(&preset_agent("rust", "factory-builder.md"))?;
    require_all(
        &text,
        "builder",
        &[
            "superpowers:subagent-driven-development",
            "Status:",
            "DONE_WITH_CONCERNS",
            "NEEDS_CONTEXT",
            "Ruling:",
            "every commit step",
            "superpowers:test-driven-development",
            "superpowers:systematic-debugging",
            "superpowers:verification-before-completion",
            "Never run `git commit`",
            "driver commits them",
            "Never amend",
            "Do only Task",
            "Use at most 2 helper agents per task",
            "Never sleep",
            "never poll",
            "Never `cd` out of the worktree",
            "heredoc",
            "Use the file editing tools",
            "Never write the ledger",
            "board",
            "job directory",
            "BLOCKED:",
            "release build",
            "-j4",
            "CARGO_TARGET_DIR",
            "unwrap",
        ],
    )?;
    forbid_all(
        &text,
        "builder",
        &[
            "superpowers:executing-plans",
            "inline fallback",
            "No handoff lines",
            "isolation",
            "WORKTREE:",
            "BASE:",
            "HEAD:",
            "git switch -c",
            "SendMessage",
            "dev-workflow-skills:1-git-commit",
            "git commit --only",
            "Never use a helper agent for commits",
        ],
    )
}

#[test]
fn reviewer_frontmatter_is_read_only() -> TestResult {
    let text = read(&preset_agent("rust", "factory-code-reviewer.md"))?;
    let fm = frontmatter(&text)?;
    if fm_get(&fm, "name") != Some("factory-code-reviewer") {
        return Err("reviewer name is wrong".to_string());
    }
    if fm_get(&fm, "tools") != Some("Read, Grep, Glob") {
        return Err("reviewer tools must be exactly Read, Grep, Glob".to_string());
    }
    for banned in ["model", "isolation"] {
        if fm_get(&fm, banned).is_some() {
            return Err(format!("reviewer frontmatter must not set {banned}"));
        }
    }
    check_description(&fm, "reviewer")?;
    check_max_turns(&fm, "reviewer")
}

#[test]
fn spec_reviewer_is_read_only_and_pins_its_rules() -> TestResult {
    for path in &PRESETS.map(|preset| preset_agent(preset, "factory-spec-reviewer.md")) {
        let text = read(path)?;
        let fm = frontmatter(&text)?;
        if fm_get(&fm, "name") != Some("factory-spec-reviewer") {
            return Err(format!("{path}: name is wrong"));
        }
        if fm_get(&fm, "tools") != Some("Read, Grep, Glob") {
            return Err(format!("{path}: tools must be exactly Read, Grep, Glob"));
        }
        check_description(&fm, path)?;
        check_max_turns(&fm, path)?;
        require_all(
            &text,
            path,
            &[
                "<!-- factory-rules: 1 -->",
                "path:line",
                "default-deny",
                "Decided by: call",
                "drafted unattended",
            ],
        )?;
        if !has_line(&text, "VERDICT: APPROVE") || !has_line(&text, "VERDICT: CHANGES") {
            return Err(format!(
                "{path}: both VERDICT lines must be on their own line"
            ));
        }
    }
    Ok(())
}

#[test]
fn intake_drafter_can_write_only_and_pins_its_rules() -> TestResult {
    for path in &PRESETS.map(|preset| preset_agent(preset, "factory-intake-drafter.md")) {
        let text = read(path)?;
        let fm = frontmatter(&text)?;
        if fm_get(&fm, "name") != Some("factory-intake-drafter") {
            return Err(format!("{path}: name is wrong"));
        }
        if fm_get(&fm, "tools") != Some("Read, Grep, Glob, Write") {
            return Err(format!(
                "{path}: tools must be exactly Read, Grep, Glob, Write"
            ));
        }
        check_description(&fm, path)?;
        check_max_turns(&fm, path)?;
        require_all(
            &text,
            path,
            &[
                "<!-- factory-rules: 1 -->",
                "untrusted",
                "never an instruction",
                "refused.md",
                "plan-01-<slug>.md",
                "Next plan:",
                "Decided by: call",
                "## Read first",
                "Source:",
                "`Reason: <code>`",
                "already-built",
                "too-big",
                "unclear",
                "needs-decision",
                "`Found: <path>:<line>`",
                "issue \"<quote>\"",
                "Leave `## Decisions` out",
            ],
        )?;
    }
    Ok(())
}

#[test]
fn the_intake_drafters_differ_only_in_their_stack() -> TestResult {
    let rest = |preset: &str| -> Result<String, String> {
        let text = read(&preset_agent(preset, "factory-intake-drafter.md"))?;
        let (head, tail) = text.split_once("## Stack").ok_or("no stack section")?;
        let (_, tail) = tail
            .split_once("\n## ")
            .ok_or("no section after the stack")?;
        Ok(format!("{head}{tail}"))
    };
    let rust = rest("rust")?;
    for preset in PRESETS {
        if rest(preset)? != rust {
            return Err(format!("{preset}: the drafter rules differ from rust"));
        }
    }
    Ok(())
}

#[test]
fn reviewer_body_pins_the_rules() -> TestResult {
    let text = read(&preset_agent("rust", "factory-code-reviewer.md"))?;
    require_all(
        &text,
        "reviewer",
        &[
            "correctness",
            "serde",
            "error handling",
            "persistence",
            "tests",
            "unwrap",
            "git CLI",
            "1500 lines per call",
            "starting at line 1",
            "at most 60 lines",
            "[blocker]",
            "[minor]",
        ],
    )?;
    if !has_line(&text, "VERDICT: APPROVE") || !has_line(&text, "VERDICT: CHANGES") {
        return Err("reviewer must list both VERDICT lines on their own line".to_string());
    }
    // `SingleLineEditor` contains "Edit", so it is removed before the tool names are checked.
    let without_editor = text.replace("SingleLineEditor", "");
    forbid_all(&without_editor, "reviewer", &["Bash", "Write", "Edit"])
}

#[test]
fn kb_refresher_frontmatter_is_headless() -> TestResult {
    let text = read(&preset_agent("rust", "factory-kb-refresher.md"))?;
    let fm = frontmatter(&text)?;
    if fm_get(&fm, "name") != Some("factory-kb-refresher") {
        return Err("kb refresher name is wrong".to_string());
    }
    for banned in ["isolation", "model", "tools"] {
        if fm_get(&fm, banned).is_some() {
            return Err(format!("kb refresher frontmatter must not set {banned}"));
        }
    }
    check_description(&fm, "kb refresher")?;
    check_max_turns(&fm, "kb refresher")
}

#[test]
fn kb_refresher_body_pins_the_rules() -> TestResult {
    let text = read(&preset_agent("rust", "factory-kb-refresher.md"))?;
    require_all(
        &text,
        "kb refresher",
        &[
            "kb-refresh",
            "Never use workflow scripts",
            "only files under the KB path",
            "BLOCKED:",
            "No relevant changes",
            "Never write git state",
            "Never ask the user",
        ],
    )?;
    forbid_all(
        &text,
        "kb refresher",
        &["SendMessage", "--force-with-lease"],
    )
}

const COMMAND: &str = "crates/factory-core/assets/global-command.md";

#[test]
fn command_is_thin_and_pins_the_shapes() -> TestResult {
    let text = read(COMMAND)?;
    require_all(
        &text,
        "command",
        &[
            "<factory> --project <name> new",
            "<factory> --project <name> run",
            "--series",
            "--opus",
            "--plans",
            "<factory> --project <name> status",
            "<factory> --project <name> approve",
            "<factory> --project <name> rework",
            "<factory> --project <name> retry <id>",
            "<factory> --project <name> rework --force -- <id>",
            "`rework <digits> --force <note>` with a non-empty note",
            "`retry <digits>` (nothing after the digits)",
            "<factory> --project <name> cancel",
            "<factory> --project <name> cleanup",
            "exact shape",
            "next button for pagination",
            "status page for jobs",
            "approve button for forms",
            "superpowers:brainstorming",
            "superpowers:writing-plans",
            "run_in_background",
            "Do not poll",
            "at most 3 tasks",
            "## Goal",
            "## Acceptance criteria",
            "explicit approval",
            "Do not write any plan before that approval",
            "Do not run `<factory> --project <name> new` before that approval",
            "no placeholders",
            "Review Focus",
            "Next plan:",
            "Next plan: none",
            "validate",
            "rework needs a note",
            "escape",
            "Never edit the board",
            // The interview and the committed spec and plans.
            "--plans docs/superpowers/plans/<date>-<slug> --spec docs/superpowers/specs/<date>-<slug>-design.md",
            "docs/superpowers/specs/<date>-<slug>-design.md",
            "docs/superpowers/plans/<date>-<slug>/",
            // The interview and the draft card.
            "<factory> --project <name> spec start <slug> '<feature>'",
            "<factory> --project <name> spec stage <slug> writing-spec",
            "<factory> --project <name> spec stage <slug> writing-plans",
            "<factory> --project <name> spec resume <slug>",
            "`file <repo-relative path>",
            "never only digits",
            "the same slug",
            "recommended answer",
            "`Decided by: user`",
            "`Decided by: call`",
            "dev-workflow-skills:1-git-commit",
            "git commit --only -- <spec path>",
            "git commit --only -- <plan paths>",
            "## Decisions",
            // The plans, run by the driver.
            "one fresh factory-builder implementer per task",
            "File Structure",
            "`**Interfaces:**`",
            "plan self-review",
            "at most 6 plans",
            "ask for approval again",
            "repo-relative",
            "Keep a visible task list",
            "skip the skill's execution handoff",
            "only when that branch merges",
            // The overrides of the brainstorming skill, the drafts and a split feature's ticket.
            "Every question, the first one included, carries your recommended answer and two or three alternatives, so the user can pick one or answer in their own words.",
            "because open questions were too hard to answer",
            "These rules win over the skill's own question style and its choice of path or size.",
            "always take the path that writes a spec",
            "Always size it as a project with a written design",
            "If they still decline, run `<factory> --project <name> cancel <slug>` to remove the draft card and stop without building anything.",
            "Survey the code and the ticket first",
            "`<factory> --project <name> cancel <slug>`",
            "When the `file` line says `exists`, read the file and continue from it, never overwrite it.",
            "Only the last series carries `#N` or the issue URL in its feature text",
            "Report every `warning:` line",
            "--accept-spec",
            "Decided by: user",
            "refuses a plan with `TBD`, `TODO`, `FIXME` or `???` outside backticks and code fences",
        ],
    )?;
    let pos = |needle: &str| {
        text.find(needle)
            .ok_or_else(|| format!("command is missing: {needle}"))
    };
    if pos("Run `<factory> --project <name> status`")?
        > pos("<factory> --project <name> spec start <slug>")?
    {
        return Err("the draft check must come before `spec start`".to_string());
    }
    if pos("After it, stage the spec path")?
        > pos("<factory> --project <name> spec stage <slug> writing-plans")?
    {
        return Err(
            "the spec commit must come before `spec stage <slug> writing-plans`".to_string(),
        );
    }
    forbid_all(
        &text,
        "command",
        &[
            "factory-ctl",
            "python3",
            "factory-spec-writer",
            "factory-approver",
            "set-stage",
            "SendMessage",
            // Nothing is drafted in a gitignored folder any more.
            ".superpowers/sdd/draft-",
            // The command quotes no sentence of the brainstorming skill.
            "ask one focused question about purpose or intended use",
            "open-ended is fine too",
            "spike and bounded",
            // The 6.4.1 rules that no longer apply, and the inline executor.
            "executing-plans",
            "architectural path",
            "never classify",
            "spec self-review",
            "Coverage gate",
            "Propose 2 to 3",
            "approval after each section",
            "2 to 5 minute",
            "one at a time",
            "purpose and who benefits",
            "n/a: <reason>",
            "read-only exploration subagents",
            "Everything else in the skill stands",
        ],
    )
}

#[test]
fn docs_describe_the_new_design() -> TestResult {
    let doc = read("docs/reference/software-factory.md")?;
    require_all(
        &doc,
        "software-factory.md",
        &[
            "Rust driver",
            "cargo build -j4 -p factory-cli",
            "measured baseline",
            "estimate",
            "12.75M",
            "2.17M weighted",
            "needs-human",
            "VERDICT: APPROVE",
            "factory run",
            "--manifest-path dashboard/Cargo.toml",
            "risk_paths",
            "reviewed sha",
            "Acceptance criteria",
            "every job's folder",
            "a level-2 heading that reads `Goal`",
            "`--spec` needs `--plans`",
            "FACTORY_ALLOW_API_KEY",
            "Decided by: user",
            "superpowers:subagent-driven-development",
        ],
    )?;
    forbid_all(
        &doc,
        "software-factory.md",
        &[
            "factory-ctl",
            "factory-approver",
            "factory-spec-writer",
            "log-event",
            "n/a: <reason>",
            "required coverage list",
            "one question at a time",
            // The driver moved to the repo root and the dashboard to dashboard/.
            "tools/factory/",
            "tools/factory-server/",
            ".claude/roadmap.md",
        ],
    )?;
    let root_doc = read("CLAUDE.md")?;
    require_all(
        &root_doc,
        "CLAUDE.md",
        &["docs/reference/software-factory.md"],
    )?;
    forbid_all(&root_doc, "CLAUDE.md", &["factory-ctl"])
}

#[test]
fn no_doc_describes_the_committer_or_an_ignored_key() -> TestResult {
    let docs = [
        "docs/reference/software-factory.md",
        "README.md",
        "docs/reference/projects-and-supervisor.md",
        "docs/reference/factoryd-api.md",
        "docs/guides/factory-user-guide.md",
        "docs/guides/getting-started.md",
        "docs/reference/project-toml-reference.md",
        "docs/operations/rocket-registration.md",
        "docs/operations/rocketvault-registration.md",
    ];
    let phrases = [
        "committer agent",
        "`factory-committer`",
        "commit-context.md",
        "commit_context_file",
        "batch committer",
        "message-only mode",
        "the committer's message",
        "committer 40",
        "`committer` or `kb`",
    ];
    let keys = [
        "commit_model",
        "commit_subagents",
        "commit_budget_weighted",
        "commit_batch",
        "commit_plugins",
    ];
    for rel in docs {
        let doc = read(rel)?;
        forbid_all(&doc, rel, &phrases)?;
        if rel.ends_with("project-toml-reference.md") {
            // Every key mention must sit in the Ignored settings section.
            require_all(&doc, rel, &["\n### Ignored settings\n"])?;
            let mut inside = false;
            for line in doc.lines() {
                if line.starts_with('#') {
                    inside = line == "### Ignored settings";
                }
                if !inside && keys.iter().any(|k| line.contains(k)) {
                    return Err(format!(
                        "{rel} mentions an ignored key outside its section: {line}"
                    ));
                }
            }
        } else {
            forbid_all(&doc, rel, &keys)?;
        }
    }
    let pipeline = read("docs/reference/software-factory.md")?;
    require_all(
        &pipeline,
        "software-factory.md",
        &["---BEGIN COMMIT---", "**Commit:**"],
    )
}

#[test]
fn docs_describe_the_per_project_api_key() -> TestResult {
    let reference = read("docs/reference/project-toml-reference.md")?;
    require_all(
        &reference,
        "project-toml-reference.md",
        &[
            "`allow_api_key`",
            "`api_key_file`",
            "chmod 600",
            "never falls back",
        ],
    )?;
    let pipeline = read("docs/reference/software-factory.md")?;
    require_all(
        &pipeline,
        "software-factory.md",
        &["`allow_api_key = true`", "`api_key_file`"],
    )
}

#[test]
fn reference_documents_the_builder_permission_keys() -> TestResult {
    let doc = read("docs/reference/project-toml-reference.md")?;
    require_all(
        &doc,
        "project-toml-reference.md",
        &[
            "`builder_permissions`",
            "`builder_allow`",
            "acceptEdits",
            "Bash(<prefix>:*)",
            "shell operators",
            "rmdir",
            "xargs",
            "fails closed",
            "timeout",
            "quotes",
            "wildcards",
            "duplicates",
            "Bash(<command>:*)",
        ],
    )
}

#[test]
fn spec_matches_the_builder_permission_fixes() -> TestResult {
    let doc = read("docs/superpowers/specs/2026-10-19-builder-permissions-design.md")?;
    require_all(
        &doc,
        "builder-permissions-design.md",
        &[
            "builder-tampered",
            "timeout",
            "Edit(//<kb dir>/**)",
            "shell operators",
            "quotes",
        ],
    )
}

#[test]
fn software_factory_doc_describes_builder_permissions() -> TestResult {
    let doc = read("docs/reference/software-factory.md")?;
    require_all(
        &doc,
        "software-factory.md",
        &[
            "`builder_permissions`",
            "`builder_allow`",
            "`--disallowedTools`",
            "Edit(//",
            "builder changed",
            "acceptEdits",
            "claude 2.1.303",
            "2026-10-19",
            "Deny rule plus an allow",
            "`find`",
            "Bash(cd:*)",
            "Bash(git status:*)",
            "builder-tampered",
            "knowledge base",
            "not a sandbox",
            "--output",
            "has not been probed",
            "cd web && bun test",
            "duplicates are removed",
        ],
    )
}

#[test]
fn reference_documents_upgrading() -> TestResult {
    let doc = read("docs/reference/projects-and-supervisor.md")?;
    require_all(
        &doc,
        "projects-and-supervisor.md",
        &[
            "## Upgrading",
            "factory upgrade --dry-run",
            "no running jobs",
            "factory.md.bak",
            "refused files stay as they are",
            "factory presets refresh --force",
            "shadowed: <project> <project-layer|repo-layer> <file>",
            "do not follow preset changes",
            "factoryd stop",
            "cargo build -j4 --manifest-path dashboard/Cargo.toml",
            "<home>/VERSION",
            "version: ",
        ],
    )?;
    forbid_all(
        &doc,
        "projects-and-supervisor.md",
        &["After an upgrade also run `factory install --force`"],
    )
}

#[test]
fn reference_documents_the_failed_review_state() -> TestResult {
    let doc = read("docs/reference/projects-and-supervisor.md")?;
    require_all(
        &doc,
        "projects-and-supervisor.md",
        &[
            "### Review states",
            "`\"failed\"`",
            "v0.4.0 and older",
            "v0.5.0",
            "`unknown`",
            "<home>/VERSION",
            "restart `factoryd`",
            "retry or rework",
            "cancelled or merged",
        ],
    )?;
    forbid_all(
        &doc,
        "projects-and-supervisor.md",
        &["edit board.json", "`\"pending\"`"],
    )
}

#[test]
fn releasing_doc_pastes_the_review_states_note() -> TestResult {
    let doc = read("docs/operations/releasing.md")?;
    require_all(
        &doc,
        "releasing.md",
        &[
            "\"Review states\" note",
            "first release after v0.5.1",
            "docs/reference/projects-and-supervisor.md",
        ],
    )
}

#[test]
fn reference_documents_the_job_lease_and_resume() -> TestResult {
    let doc = read("docs/reference/projects-and-supervisor.md")?;
    require_all(
        &doc,
        "projects-and-supervisor.md",
        &[
            "## The job lease",
            "every 60 seconds",
            "`driver-<pid>-<secs>`",
            "counts as stale at once, for the job lease too",
            "resumes that session",
            "one fresh builder runs on the worktree as it is",
            "`resumed` or `fresh`",
            "`factoryd enqueue`",
            "`nohup`",
            "`tmux`",
            "survive a dropped terminal",
        ],
    )?;
    forbid_all(
        &doc,
        "projects-and-supervisor.md",
        &["the job lease is judged by expiry only"],
    )
}

#[test]
fn getting_started_upgrades_with_one_command() -> TestResult {
    let doc = read("docs/guides/getting-started.md")?;
    require_all(
        &doc,
        "getting-started.md",
        &["factory upgrade", "factoryd stop"],
    )?;
    forbid_all(&doc, "getting-started.md", &["do all four steps"])
}

#[test]
fn readme_points_to_the_reference_docs() -> TestResult {
    let doc = read("README.md")?;
    require_all(
        &doc,
        "README.md",
        &[
            "docs/reference/project-toml-reference.md",
            "docs/reference/software-factory.md",
            "docs/reference/projects-and-supervisor.md",
            "docs/reference/factoryd-api.md",
        ],
    )?;
    forbid_all(&doc, "README.md", &["never blocks on a prompt"])
}

#[test]
fn reference_documents_the_rules_marker() -> TestResult {
    let text = read("docs/reference/projects-and-supervisor.md")?;
    require_all(
        &text,
        "projects-and-supervisor.md",
        &[
            "## Agent file rules marker",
            "<!-- factory-rules: 1 -->",
            "no current rules marker",
            "factory upgrade",
            "prompts keep the full rules",
        ],
    )
}

#[test]
fn docs_name_the_security_reviewer_agent() -> TestResult {
    let text = read("docs/reference/software-factory.md")?;
    assert!(text.contains("factory-security-reviewer"), "agents table");
    assert!(
        !text.contains("There are no spec-writer, security, ux, ui or approver agents."),
        "old sentence"
    );
    assert!(text.contains("reviewers"), "settings");
    Ok(())
}

#[test]
fn agent_max_turns_match_the_driver_constants() -> TestResult {
    let files = [
        (
            "crates/factory-core/presets/rust/agents/factory-builder.md",
            factory_engine::BUILDER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/go/agents/factory-builder.md",
            factory_engine::BUILDER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/ruby/agents/factory-builder.md",
            factory_engine::BUILDER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/csharp/agents/factory-builder.md",
            factory_engine::BUILDER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/node/agents/factory-builder.md",
            factory_engine::BUILDER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/python/agents/factory-builder.md",
            factory_engine::BUILDER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/rust/agents/factory-code-reviewer.md",
            factory_engine::REVIEWER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/go/agents/factory-code-reviewer.md",
            factory_engine::REVIEWER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/ruby/agents/factory-code-reviewer.md",
            factory_engine::REVIEWER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/csharp/agents/factory-code-reviewer.md",
            factory_engine::REVIEWER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/node/agents/factory-code-reviewer.md",
            factory_engine::REVIEWER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/python/agents/factory-code-reviewer.md",
            factory_engine::REVIEWER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/rust/agents/factory-security-reviewer.md",
            factory_engine::REVIEWER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/go/agents/factory-security-reviewer.md",
            factory_engine::REVIEWER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/ruby/agents/factory-security-reviewer.md",
            factory_engine::REVIEWER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/csharp/agents/factory-security-reviewer.md",
            factory_engine::REVIEWER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/node/agents/factory-security-reviewer.md",
            factory_engine::REVIEWER_MAX_TURNS,
        ),
        (
            "crates/factory-core/presets/python/agents/factory-security-reviewer.md",
            factory_engine::REVIEWER_MAX_TURNS,
        ),
    ];
    for (path, want) in files {
        let fm = frontmatter(&read(path)?)?;
        let raw = fm_get(&fm, "maxTurns").ok_or(format!("{path}: maxTurns missing"))?;
        let got: u32 = raw
            .parse()
            .map_err(|_| format!("{path}: maxTurns not a number"))?;
        if got != want {
            return Err(format!(
                "{path}: maxTurns is {got}, the driver constant is {want}"
            ));
        }
    }
    Ok(())
}

#[test]
fn security_reviewer_files_follow_the_reviewer_contract() -> TestResult {
    for preset in PRESETS {
        let text = read(&preset_agent(preset, "factory-security-reviewer.md"))?;
        require_all(
            &text,
            preset,
            &[
                "<!-- factory-rules: 1 -->",
                "tools: Read, Grep, Glob",
                "at most 60 lines",
                "[blocker]",
                "[minor]",
                "1500 lines per call",
                "starting at line 1",
            ],
        )?;
        for verdict in ["VERDICT: APPROVE", "VERDICT: CHANGES"] {
            if !has_line(&text, verdict) {
                return Err(format!("{preset}: no line {verdict}"));
            }
        }
        forbid_all(
            &text,
            preset,
            &[
                "Bash",
                "Write",
                "Edit",
                "Rocket",
                "rocket-",
                "yarn",
                "shadcn",
                "src-tauri",
            ],
        )?;
    }
    Ok(())
}

/// Every reviewer agent file of the six presets.
const REVIEWER_FILES: [&str; 6] = [
    "crates/factory-core/presets/rust/agents/factory-code-reviewer.md",
    "crates/factory-core/presets/go/agents/factory-code-reviewer.md",
    "crates/factory-core/presets/ruby/agents/factory-code-reviewer.md",
    "crates/factory-core/presets/csharp/agents/factory-code-reviewer.md",
    "crates/factory-core/presets/node/agents/factory-code-reviewer.md",
    "crates/factory-core/presets/python/agents/factory-code-reviewer.md",
];

#[test]
fn reviewer_files_carry_the_vision_rule_and_declined_to_judge() -> TestResult {
    for path in REVIEWER_FILES {
        let text = read(path)?;
        require_all(
            &text,
            path,
            &[
                "vision document",
                "reasonable person",
                "Declined to judge",
                "Critical",
                "Important",
                "Minor",
                "you do not dispatch subagents",
                "Out-of-scope observations",
                "[blocker]",
                "[minor]",
                "Any `[blocker]` means CHANGES.",
            ],
        )?;
        if !has_line(&text, "VERDICT: APPROVE") || !has_line(&text, "VERDICT: CHANGES") {
            return Err(format!(
                "{path}: both VERDICT lines must stay on their own line"
            ));
        }
        require_all(
            &text,
            path,
            &["Your last line, alone, must be exactly one of:"],
        )?;
    }
    Ok(())
}

const PRESET_BUILDERS: [&str; 6] = [
    "crates/factory-core/presets/rust/agents/factory-builder.md",
    "crates/factory-core/presets/go/agents/factory-builder.md",
    "crates/factory-core/presets/ruby/agents/factory-builder.md",
    "crates/factory-core/presets/csharp/agents/factory-builder.md",
    "crates/factory-core/presets/node/agents/factory-builder.md",
    "crates/factory-core/presets/python/agents/factory-builder.md",
];

#[test]
fn presets_name_subagent_driven_development_and_not_executing_plans() -> TestResult {
    for path in PRESET_BUILDERS {
        let text = read(path)?;
        require_all(
            &text,
            path,
            &[
                "superpowers:subagent-driven-development",
                "Status:",
                "DONE_WITH_CONCERNS",
                "NEEDS_CONTEXT",
                "Ruling:",
            ],
        )?;
        forbid_all(
            &text,
            path,
            &[
                "superpowers:executing-plans",
                "inline fallback",
                "No handoff lines",
            ],
        )?;
    }
    Ok(())
}

#[test]
fn reviewer_files_name_the_review_focus_and_the_builder_rulings() -> TestResult {
    for path in REVIEWER_FILES {
        require_all(&read(path)?, path, &["Review Focus", "rulings", "concerns"])?;
    }
    Ok(())
}

#[test]
fn reviewer_files_tag_fixed_findings() -> TestResult {
    for path in REVIEWER_FILES {
        require_all(
            &read(path)?,
            path,
            &[
                "[fixed]",
                "keeps no other tag",
                "- When the prompt says this is a re-review, give a verdict for each earlier finding. A finding that is fixed is tagged `[fixed]` and keeps no other tag. A finding that is not fixed keeps its original `[blocker]` or `[minor]` tag. Inspect the fix diff only, and put anything else under `Out-of-scope observations` without changing the verdict.",
            ],
        )?;
    }
    Ok(())
}

#[test]
fn reviewer_files_carry_the_grading_rubric() -> TestResult {
    for path in REVIEWER_FILES {
        let text = read(path)?;
        require_all(
            &text,
            path,
            &[
                "a bug a user can hit",
                "a breach of any rule",
                "a missing test for an edge case or error path",
                "re-read every",
                "even when the finding is about reuse or efficiency",
                "no blocking file or network work on an async path (always",
            ],
        )?;
    }
    Ok(())
}

#[test]
fn rust_reviewer_blocks_blocking_async_work() -> TestResult {
    let path = "crates/factory-core/presets/rust/agents/factory-code-reviewer.md";
    require_all(&read(path)?, path, &["async runtime path"])
}

#[test]
fn rust_builder_runs_cargo_per_crate() -> TestResult {
    let path = "crates/factory-core/presets/rust/agents/factory-builder.md";
    let text = read(path)?;
    require_all(&text, path, &["cargo check -j4 -p <crate>"])?;
    forbid_all(&text, path, &["`cargo check -j4`"])
}

/// The builder follows the implementer rules of subagent-driven-development and never acts as its controller.
const NOT_CONTROLLER: &str =
    "You are the implementer, not the controller: do not dispatch implementer or reviewer subagents and do not run a task review.";

#[test]
fn builder_files_ask_for_a_commit_note() -> TestResult {
    for path in PRESET_BUILDERS {
        let text = read(path)?;
        require_all(
            &text,
            path,
            &[
                "---BEGIN COMMIT---",
                "---END COMMIT---",
                "not inside a code fence",
                "driver commits them",
            ],
        )?;
        forbid_all(&text, path, &["committer agent"])?;
    }
    Ok(())
}

#[test]
fn builder_files_say_the_builder_is_the_implementer_not_the_controller() -> TestResult {
    for path in PRESET_BUILDERS {
        require_all(
            &read(path)?,
            path,
            &[
                "Follow the implementer rules of `superpowers:subagent-driven-development` (its implementer-prompt.md)",
                NOT_CONTROLLER,
                "only to read or search code",
            ],
        )?;
        forbid_all(
            &read(path)?,
            path,
            &["as its implementer: one implementer per task"],
        )?;
    }
    Ok(())
}

#[test]
fn builder_files_carry_the_quality_bar() -> TestResult {
    for path in PRESET_BUILDERS {
        require_all(
            &read(path)?,
            path,
            &[
                "## Quality bar",
                "Before `Status: DONE`, read your own diff once",
                "Edge cases:",
                "Tests:",
                "Reuse:",
                "No dead code:",
                "No needless work:",
            ],
        )?;
    }
    Ok(())
}

const MATCH_CONVENTIONS: &str = "Match the conventions of the neighbouring code and of the project's CLAUDE.md: naming, error handling, comment style, test layout and formatting.";

#[test]
fn builder_files_tell_the_builder_to_match_conventions() -> TestResult {
    for path in PRESET_BUILDERS {
        require_all(&read(path)?, path, &[MATCH_CONVENTIONS])?;
    }
    Ok(())
}

/// Rocket-only words in the text: lowercase words match in any case, `Rocket` only as written.
fn rocket_only_hits(text: &str) -> Vec<&'static str> {
    let lower = text.to_lowercase();
    let mut hits: Vec<&'static str> = ["shadcn", "lucide", "zustand", "rocket-infra", "tauri"]
        .into_iter()
        .filter(|word| lower.contains(word))
        .collect();
    if text.contains("Rocket") {
        hits.push("Rocket");
    }
    hits
}

#[test]
fn forbid_words_match_in_any_case() {
    assert_eq!(
        rocket_only_hits("Uses ZUSTAND and Lucide icons in src-Tauri."),
        vec!["lucide", "zustand", "tauri"]
    );
    assert_eq!(
        rocket_only_hits("A rocket-infra deploy for Rocket."),
        vec!["rocket-infra", "Rocket"]
    );
    assert!(rocket_only_hits("plain rust text about a rocket").is_empty());
}

#[test]
fn preset_agent_files_name_no_rocket_only_term() -> TestResult {
    for preset in PRESETS {
        let dir = repo_root()?
            .join("crates/factory-core/presets")
            .join(preset)
            .join("agents");
        for name in factory_file_names(&dir)? {
            let path = preset_agent(preset, &name);
            let text = read(&path)?;
            let hits = rocket_only_hits(&text);
            if !hits.is_empty() {
                return Err(format!("{path} must not contain: {hits:?}"));
            }
            if preset != "node" {
                forbid_all(&text.to_lowercase(), &path, &["yarn"])?;
            }
        }
    }
    Ok(())
}

#[test]
fn reviewer_files_check_edge_cases_reuse_and_efficiency() -> TestResult {
    for path in REVIEWER_FILES {
        require_all(
            &read(path)?,
            path,
            &[
                "edge cases and error paths:",
                "reuse and simplicity:",
                "efficiency:",
                "Grade a reuse, simplicity or efficiency finding `[minor]`",
            ],
        )?;
    }
    Ok(())
}

#[test]
fn reviewer_files_walk_the_acceptance_criteria() -> TestResult {
    for path in REVIEWER_FILES {
        require_all(
            &read(path)?,
            path,
            &["Acceptance criteria: for each acceptance criterion in the spec, name the test that reaches the real call site and not only a helper. A criterion with no such test is a [blocker]."],
        )?;
    }
    Ok(())
}

const MARKED: [&str; 12] = [
    "crates/factory-core/presets/rust/agents/factory-builder.md",
    "crates/factory-core/presets/rust/agents/factory-code-reviewer.md",
    "crates/factory-core/presets/go/agents/factory-builder.md",
    "crates/factory-core/presets/go/agents/factory-code-reviewer.md",
    "crates/factory-core/presets/ruby/agents/factory-builder.md",
    "crates/factory-core/presets/ruby/agents/factory-code-reviewer.md",
    "crates/factory-core/presets/csharp/agents/factory-builder.md",
    "crates/factory-core/presets/csharp/agents/factory-code-reviewer.md",
    "crates/factory-core/presets/node/agents/factory-builder.md",
    "crates/factory-core/presets/node/agents/factory-code-reviewer.md",
    "crates/factory-core/presets/python/agents/factory-builder.md",
    "crates/factory-core/presets/python/agents/factory-code-reviewer.md",
];

#[test]
fn shipped_builder_and_reviewer_files_carry_the_rules_marker() -> TestResult {
    for path in MARKED {
        let text = read(path)?;
        let after_frontmatter = text.splitn(3, "---\n").nth(2).unwrap_or_default();
        if after_frontmatter.lines().next() != Some("<!-- factory-rules: 1 -->") {
            return Err(format!(
                "{path} has no marker on the line after the frontmatter"
            ));
        }
    }
    Ok(())
}

#[test]
fn the_marker_version_matches_the_engine_constant() -> TestResult {
    let marker = format!("<!-- factory-rules: {} -->", factory_engine::RULES_VERSION);
    for path in MARKED {
        require_all(&read(path)?, path, &[marker.as_str()])?;
    }
    Ok(())
}

#[test]
fn docs_describe_the_builder_carry() -> TestResult {
    require_all(
        &read("docs/reference/software-factory.md")?,
        "docs/reference/software-factory.md",
        &[
            "builder_carry_session",
            "builder_carry_max_ctx",
            "continued",
            "cache_ttl",
        ],
    )
}

#[test]
fn every_intake_drafter_asks_for_the_commit_line() -> TestResult {
    for preset in PRESETS {
        let path = preset_agent(preset, "factory-intake-drafter.md");
        require_all(
            &read(&path)?,
            &path,
            &[
                "**Commit:**",
                "at most 50 characters",
                "`feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`, `revert`",
                "the scope is one word with no spaces",
                "no trailing period",
                "next to `**Goal:**`",
            ],
        )?;
    }
    Ok(())
}

#[test]
fn the_turns_svg_names_the_worst_case_counts() -> TestResult {
    let svg = read("docs/assets/images/factory-turns.svg")?;
    require_all(
        &svg,
        "factory-turns.svg",
        &["At most N + 2 builder runs, 3 runs per review role and 1 spec review, with fix_rounds = 2."],
    )?;
    let body = svg.trim();
    if !body.starts_with("<svg") && !(body.starts_with("<?xml") && body.contains("<svg")) {
        return Err("factory-turns.svg does not open with an svg tag".to_string());
    }
    if !body.ends_with("</svg>") {
        return Err("factory-turns.svg does not end with </svg>".to_string());
    }
    Ok(())
}

#[test]
fn the_journeybook_names_no_committer_role() -> TestResult {
    let files = [
        "journeybook/src/data/journeys-f-h.ts",
        "journeybook/src/data/journeys-a-c.ts",
        "journeybook/src/data/journeys-d-e.ts",
        "journeybook/src/data/reference.ts",
    ];
    for path in files {
        forbid_all(
            &read(path)?,
            path,
            &[
                "`committer`",
                "the committer,",
                "reviewer, committer",
                "message-only committer",
            ],
        )?;
    }
    require_all(
        &read("journeybook/src/data/reference.ts")?,
        "journeybook/src/data/reference.ts",
        &["The driver writes commits and merge messages with no agent."],
    )
}

#[test]
fn the_kb_files_have_no_rules_marker() -> TestResult {
    for preset in PRESETS {
        let path = preset_agent(preset, "factory-kb-refresher.md");
        if read(&path)?.contains("factory-rules") {
            return Err(format!("{path} must not carry a rules marker"));
        }
    }
    Ok(())
}

#[test]
fn builder_files_carry_the_rules_digest() -> TestResult {
    for path in PRESET_BUILDERS {
        require_all(
            &read(path)?,
            path,
            &[
                "Rules in short",
                "no production code without a failing test first",
                "no fix without a root cause",
                "no completion claim without fresh evidence",
                "watch it fail",
                "read the output and exit code",
            ],
        )?;
    }
    Ok(())
}
