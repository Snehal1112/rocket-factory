use std::path::{Path, PathBuf};

use clap::{error::ErrorKind, Parser};
use factory_cli::{project, Cli, Command};
use factory_core::{added_test_files, classify_paths, resolve, DiffClass, Home};
use factory_engine::RepoTip;
use factory_git::Repo;
use git2::{Repository, RepositoryInitOptions, Signature};

struct Env {
    tmp: tempfile::TempDir,
    home: Home,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = Home::at(tmp.path().join("home"));
    Env { tmp, home }
}

fn make_repo(parent: &Path, folder: &str, branch: &str) -> PathBuf {
    let path = parent.join(folder);
    std::fs::create_dir_all(&path).expect("mkdir");
    let mut opts = RepositoryInitOptions::new();
    opts.initial_head(branch);
    let repo = Repository::init_opts(&path, &opts).expect("init");
    // The user's global git config may turn signing on.
    repo.config()
        .expect("config")
        .set_bool("commit.gpgsign", false)
        .expect("gpgsign");
    std::fs::write(path.join("a.txt"), "a").expect("write");
    let mut index = repo.index().expect("index");
    index.add_path(Path::new("a.txt")).expect("add");
    let tree = repo
        .find_tree(index.write_tree().expect("tree"))
        .expect("find");
    let sig = Signature::now("t", "t@t").expect("sig");
    repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .expect("commit");
    path
}

fn run(e: &Env, args: &[&str]) -> Result<String, factory_cli::CliError> {
    let mut full = vec!["factory", "project"];
    full.extend_from_slice(args);
    let cli = Cli::try_parse_from(full).expect("parse");
    match cli.command {
        Command::Project { cmd } => project::run(&e.home, cmd),
        _ => unreachable!(),
    }
}

fn s(p: &Path) -> &str {
    p.to_str().expect("utf8")
}

fn add_demo(e: &Env) -> PathBuf {
    let repo = make_repo(e.tmp.path(), "demo-repo", "main");
    run(
        e,
        &[
            "add",
            s(&repo),
            "--preset",
            "rust",
            "--name",
            "demo",
            "--base",
            "main",
        ],
    )
    .expect("add");
    repo
}

#[test]
fn add_then_list() {
    let e = env();
    let repo = make_repo(e.tmp.path(), "r1", "main");
    let out = run(
        &e,
        &[
            "add",
            s(&repo),
            "--preset",
            "rust",
            "--name",
            "demo",
            "--base",
            "main",
        ],
    )
    .expect("add");
    assert!(out.contains(s(&e.home.project_dir("demo"))), "{out}");
    assert!(e.home.presets_dir().join("rust/config.toml").exists());
    let canon = std::fs::canonicalize(&repo).expect("canon");
    assert_eq!(
        run(&e, &["list"]).expect("list"),
        format!("demo rust main {}", canon.display())
    );
}

#[test]
fn add_records_the_current_branch_when_no_base_is_given() {
    let e = env();
    let repo = make_repo(e.tmp.path(), "r1", "trunk");
    run(&e, &["add", s(&repo), "--preset", "go", "--name", "demo"]).expect("add");
    assert!(run(&e, &["list"])
        .expect("list")
        .starts_with("demo go trunk "));
}

#[test]
fn add_with_the_python_preset_gives_the_uv_gates() {
    let e = env();
    let path = make_repo(e.tmp.path(), "r1", "main");
    run(
        &e,
        &["add", s(&path), "--preset", "python", "--name", "demo"],
    )
    .expect("add");
    let repo = Repo::open(&path).expect("open").with_base_branch("main");
    let resolved = resolve(&e.home, "demo", &RepoTip(&repo)).expect("resolve");
    assert!(resolved.problems.is_empty(), "{:?}", resolved.problems);
    let config = resolved.config;
    assert_eq!(config.setup, ["uv sync --locked"]);
    assert_eq!(config.checks.len(), 1);
    assert_eq!(config.checks[0].commands, ["uv run --locked pytest"]);
    assert_eq!(
        config.checks[0].format,
        ["uv run --locked ruff format --check"]
    );
    assert_eq!(config.checks[0].lint, ["uv run --locked ruff check"]);
    assert_eq!(
        classify_paths(&["services/api/uv.lock"], &config),
        DiffClass::Risky
    );
    let diff = "diff --git a/src/pkg/test_x.py b/src/pkg/test_x.py\n--- a/src/pkg/test_x.py\n+++ b/src/pkg/test_x.py\n@@ -1,1 +1,2 @@\n+x = 1\n";
    assert_eq!(added_test_files(diff, &config), ["src/pkg/test_x.py"]);
}

#[test]
fn the_name_defaults_to_the_lowercased_folder() {
    let e = env();
    let ok = make_repo(e.tmp.path(), "Good-Repo", "main");
    run(&e, &["add", s(&ok), "--preset", "rust"]).expect("add");
    assert!(run(&e, &["list"]).expect("list").starts_with("good-repo "));
    let bad = make_repo(e.tmp.path(), "My Repo", "main");
    let err = run(&e, &["add", s(&bad), "--preset", "rust"])
        .expect_err("refused")
        .to_string();
    assert!(err.contains("--name"), "{err}");
}

#[test]
fn add_refusals() {
    let e = env();
    let plain = e.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).expect("mkdir");
    assert!(run(&e, &["add", s(&plain), "--preset", "rust", "--name", "p"]).is_err());
    let repo = make_repo(e.tmp.path(), "r1", "main");
    let err = run(&e, &["add", s(&repo), "--preset", "nope", "--name", "p"])
        .expect_err("preset")
        .to_string();
    assert!(err.contains("unknown preset"), "{err}");
    let err = run(
        &e,
        &[
            "add",
            s(&repo),
            "--preset",
            "rust",
            "--name",
            "p",
            "--base",
            "ghost",
        ],
    )
    .expect_err("base")
    .to_string();
    assert!(err.contains("ghost"), "{err}");
    run(&e, &["add", s(&repo), "--preset", "rust", "--name", "p"]).expect("add");
    let other = make_repo(e.tmp.path(), "r2", "main");
    let err = run(&e, &["add", s(&other), "--preset", "rust", "--name", "p"])
        .expect_err("dup name")
        .to_string();
    assert!(err.contains("already exists"), "{err}");
    let err = run(&e, &["add", s(&repo), "--preset", "rust", "--name", "q"])
        .expect_err("dup repo")
        .to_string();
    assert!(err.contains("project p already covers"), "{err}");
}

#[test]
fn list_shows_a_missing_repo_as_disabled_and_keeps_the_others() {
    let e = env();
    let gone = make_repo(e.tmp.path(), "gone", "main");
    run(&e, &["add", s(&gone), "--preset", "rust", "--name", "demo"]).expect("add");
    let other = make_repo(e.tmp.path(), "other", "main");
    run(&e, &["add", s(&other), "--preset", "go", "--name", "other"]).expect("add");
    std::fs::remove_dir_all(&gone).expect("rm");
    let out = run(&e, &["list"]).expect("list");
    assert!(
        out.contains("demo  disabled: repo path is missing"),
        "{out}"
    );
    assert!(out.contains("other go main"), "{out}");
}

#[test]
fn show_prints_the_resolved_project() {
    let e = env();
    let repo = add_demo(&e);
    let out = run(&e, &["show", "demo"]).expect("show");
    let canon = std::fs::canonicalize(&repo).expect("canon");
    for want in [
        format!("repo: {}", canon.display()),
        "preset: rust".to_string(),
        "base branch: main".to_string(),
        "state folder:".to_string(),
        "worktrees folder:".to_string(),
        "risk paths:".to_string(),
        "tickets on merge: true".to_string(),
        "agent files:".to_string(),
        "problems: none".to_string(),
    ] {
        assert!(out.contains(&want), "missing {want:?} in\n{out}");
    }
    assert!(out.contains("factory-builder.md"), "{out}");
    assert!(!out.contains("degraded"), "{out}");
}

#[test]
fn show_prints_every_setting_with_its_value_and_source() {
    let e = env();
    add_demo(&e);
    let out = run(&e, &["show", "demo"]).expect("show");
    for want in [
        "settings:",
        "  builder_carry_max_ctx = 45000 (default)",
        "  read_first = [\"CLAUDE.md\"] (preset)",
        "  base_branch = \"main\" (project)",
        "  reviewer_model_large = \"claude-opus-5-5\" (default)",
        "  checks = 3 rules (preset)",
        "  unchecked_paths = 8 entries (preset)",
        "  builder_rules = 3 entries (preset)",
    ] {
        assert!(out.contains(want), "missing {want:?} in\n{out}");
    }
}

#[test]
fn defaults_adds_the_settings_block_to_an_older_file_once() {
    let e = env();
    let repo = add_demo(&e);
    let path = e.home.project_dir("demo").join("project.toml");
    let bare = format!(
        "repo = \"{}\"\npreset = \"rust\"\n\n[settings]\nbase_branch = \"main\"\n",
        s(&std::fs::canonicalize(&repo).expect("canon"))
    );
    std::fs::write(&path, &bare).expect("write");
    let out = run(&e, &["defaults", "demo"]).expect("defaults");
    assert!(out.contains("demo: added the settings block"), "{out}");
    let text = std::fs::read_to_string(&path).expect("read");
    assert!(text.starts_with(&bare), "{text}");
    assert!(text.contains("# builder_carry_max_ctx = 45000"), "{text}");
    let out = run(&e, &["defaults", "--all"]).expect("defaults --all");
    assert!(out.contains("demo: already lists every setting"), "{out}");
}

#[test]
fn defaults_needs_a_name_or_all() {
    let e = env();
    assert!(run(&e, &["defaults"]).is_err());
    let both = Cli::try_parse_from(["factory", "project", "defaults", "demo", "--all"]);
    assert_eq!(
        both.err().map(|e| e.kind()),
        Some(ErrorKind::ArgumentConflict)
    );
}

fn add_setting(e: &Env, line: &str) {
    let file = e.home.project_dir("demo").join("project.toml");
    let text = std::fs::read_to_string(&file).expect("read").replacen(
        "[settings]\n",
        &format!("[settings]\n{line}\n"),
        1,
    );
    std::fs::write(file, text).expect("write");
}

#[test]
fn show_prints_the_plan_rules_block_after_the_agent_files_line() {
    let e = env();
    add_demo(&e);
    add_setting(&e, "plan_rules = [\"first rule\", \"second rule\"]");
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(
        out.contains("\nplan rules:\n- first rule\n- second rule\n"),
        "{out}"
    );
    let agents = out.find("agent files:").expect("agent files");
    assert!(
        agents < out.find("plan rules:").expect("plan rules"),
        "{out}"
    );
    assert!(!out.contains("degraded"), "{out}");
    assert!(out.contains("problems: none"), "{out}");
}

/// Shows a demo project with `reviewers` set and the security agent file removed from its preset.
fn show_without_security_agent(reviewers: &str) -> String {
    let e = env();
    add_demo(&e);
    add_setting(&e, &format!("reviewers = {reviewers}"));
    let agent = e
        .home
        .presets_dir()
        .join("rust/agents/factory-security-reviewer.md");
    std::fs::remove_file(&agent).expect("remove the security agent");
    run(&e, &["show", "demo"]).expect("show")
}

#[test]
fn project_show_reports_a_missing_security_agent() {
    let out = show_without_security_agent("[\"code\", \"security\"]");
    assert!(out.contains("problems:"), "{out}");
    assert!(
        out.contains("factory-security-reviewer.md was not found"),
        "{out}"
    );
}

#[test]
fn project_show_ignores_security_when_it_is_not_enabled() {
    let out = show_without_security_agent("[\"code\"]");
    assert!(!out.contains("factory-security-reviewer.md"), "{out}");
}

/// Shows a demo project with the drafter agent file removed from its preset and `intake` set as given.
fn show_without_drafter_agent(intake: Option<bool>) -> String {
    let e = env();
    add_demo(&e);
    if let Some(on) = intake {
        add_setting(&e, &format!("intake = {on}"));
    }
    let agent = e
        .home
        .presets_dir()
        .join("rust/agents/factory-intake-drafter.md");
    std::fs::remove_file(&agent).expect("remove the drafter agent");
    run(&e, &["show", "demo"]).expect("show")
}

#[test]
fn project_show_reports_a_missing_drafter_agent_file_when_intake_is_on() {
    let out = show_without_drafter_agent(Some(true));
    assert!(
        out.contains(
            "intake is on but factory-intake-drafter.md was not found; run factory presets refresh"
        ),
        "{out}"
    );
}

#[test]
fn project_show_has_no_intake_problem_when_intake_is_off() {
    let out = show_without_drafter_agent(None);
    assert!(!out.contains("intake is on"), "{out}");
}

#[test]
fn show_prints_nothing_extra_without_plan_rules() {
    let e = env();
    add_demo(&e);
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(!out.contains("plan rules"), "{out}");
}

#[test]
fn show_reports_a_missing_base_branch_as_degraded() {
    let e = env();
    add_demo(&e);
    let file = e.home.project_dir("demo").join("project.toml");
    let text = std::fs::read_to_string(&file)
        .expect("read")
        .replace("\"main\"", "\"gone\"");
    std::fs::write(&file, text).expect("write");
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(out.contains("degraded"), "{out}");
    assert!(out.contains("gone"), "{out}");
    assert!(!out.contains("builder commands"), "{out}");
}

#[test]
fn project_show_lists_the_builder_commands() {
    let e = env();
    add_demo(&e);
    let out = run(&e, &["show", "demo"]).expect("show");
    for want in [
        "builder commands:",
        "- Bash(cargo test:*)",
        "- Bash(cargo add:*)",
        "plus the base read commands",
    ] {
        assert!(out.contains(want), "missing {want:?} in\n{out}");
    }
    assert!(!out.contains("- Bash(cd:*)"), "{out}");
    assert!(!out.contains("Bash(cargo:*)"), "{out}");
}

#[test]
fn project_show_lists_a_project_builder_allow_in_place_of_the_preset() {
    let e = env();
    add_demo(&e);
    add_setting(&e, "builder_allow = [\"Bash(make lint:*)\"]");
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(out.contains("- Bash(make lint:*)"), "{out}");
    assert!(!out.contains("- Bash(cargo add:*)"), "{out}");
}

#[test]
fn project_show_says_when_builder_permissions_are_off() {
    let e = env();
    add_demo(&e);
    add_setting(&e, "builder_permissions = false");
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(
        out.contains("builder commands:\nnot set by the factory (builder_permissions = false)"),
        "{out}"
    );
    assert!(!out.contains("plus the base read commands"), "{out}");
}

#[test]
fn project_show_says_codex_does_not_use_builder_commands() {
    let e = env();
    add_demo(&e);
    add_setting(&e, "agent_cli = \"codex\"");
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(
        out.contains("builder commands:\nnot used by codex"),
        "{out}"
    );
}

#[test]
fn show_reports_an_override_the_engine_would_reject() {
    let e = env();
    let repo = add_demo(&e);
    let git = Repository::open(&repo).expect("open");
    std::fs::create_dir_all(repo.join(".factory")).expect("mkdir");
    std::fs::write(
        repo.join(".factory/override.toml"),
        "[[checks]]\npaths = [\"**\"]\ncommands = [\"cargo test --workspace\"]\n",
    )
    .expect("write");
    let mut index = git.index().expect("index");
    index
        .add_path(Path::new(".factory/override.toml"))
        .expect("add");
    let tree = git
        .find_tree(index.write_tree().expect("tree"))
        .expect("find");
    let sig = Signature::now("t", "t@t").expect("sig");
    let parent = git.head().expect("head").peel_to_commit().expect("commit");
    git.commit(Some("HEAD"), &sig, &sig, "override", &tree, &[&parent])
        .expect("commit");
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(out.contains("would be rejected"), "{out}");
}

#[test]
fn remove_deletes_only_the_project_folder() {
    let e = env();
    let repo = add_demo(&e);
    run(&e, &["remove", "demo"]).expect("remove");
    assert!(!e.home.project_dir("demo").exists());
    assert!(repo.join(".git").exists());
    assert!(e.home.presets_dir().join("rust/config.toml").exists());
    assert!(run(&e, &["remove", "demo"]).is_err());
}

#[test]
fn remove_refuses_open_jobs_unless_forced() {
    let e = env();
    add_demo(&e);
    let state = e.home.project_dir("demo").join("state");
    let mut board = factory_core::Board::default();
    board.jobs.push(factory_core::Job::new(
        "001",
        "2026-10-13-001-x",
        "x",
        "2026-10-13",
        "feature",
        0.0,
    ));
    board.save(&state.join("board.json")).expect("save");
    let err = run(&e, &["remove", "demo"])
        .expect_err("refused")
        .to_string();
    assert!(err.contains("--force") && err.contains("001"), "{err}");
    assert!(e.home.project_dir("demo").exists());
    run(&e, &["remove", "demo", "--force"]).expect("forced");
    assert!(!e.home.project_dir("demo").exists());
}

#[test]
fn add_without_arguments_is_a_usage_error() {
    let err = Cli::try_parse_from(["factory", "project", "add"]).expect_err("needs args");
    assert_eq!(err.kind(), ErrorKind::MissingRequiredArgument);
}

#[test]
fn add_accepts_a_non_canonical_path_and_names_it_from_the_real_folder() {
    let e = env();
    let repo = make_repo(e.tmp.path(), "Real", "main");
    std::fs::create_dir_all(e.tmp.path().join("x")).expect("mkdir");
    let odd = e.tmp.path().join("x").join("..").join("Real").join(".");
    run(&e, &["add", s(&odd), "--preset", "rust"]).expect("add");
    let canon = std::fs::canonicalize(&repo).expect("canon");
    assert_eq!(
        run(&e, &["list"]).expect("list"),
        format!("real rust main {}", canon.display())
    );
}

/// Restores the process working directory when dropped, also when the test panics.
struct CwdGuard(PathBuf);

impl CwdGuard {
    fn change_to(dir: &Path) -> CwdGuard {
        let old = std::env::current_dir().expect("cwd");
        std::env::set_current_dir(dir).expect("chdir");
        CwdGuard(old)
    }
}

impl Drop for CwdGuard {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.0);
    }
}

#[test]
fn add_accepts_a_relative_path() {
    // The current directory is process wide, so only this test changes it.
    let e = env();
    make_repo(e.tmp.path(), "rel", "main");
    let out = {
        let _cwd = CwdGuard::change_to(&e.tmp.path().join("rel"));
        run(&e, &["add", ".", "--preset", "rust"])
    };
    out.expect("add");
    assert!(run(&e, &["list"])
        .expect("list")
        .starts_with("rel rust main "));
}

#[test]
fn add_refuses_a_path_that_does_not_exist() {
    let e = env();
    let err = run(
        &e,
        &["add", "/no/such/dir", "--preset", "rust", "--name", "x"],
    )
    .expect_err("refused")
    .to_string();
    assert!(err.contains("not usable"), "{err}");
}

/// Commits `entries` (path, content, filemode) on top of HEAD, creating folders in the tree.
fn commit_entries(repo: &Path, entries: &[(&str, &[u8], i32)]) {
    let git = Repository::open(repo).expect("open");
    let parent = git.head().expect("head").peel_to_commit().expect("commit");
    let mut index = git.index().expect("index");
    for (path, content, mode) in entries {
        let entry = git2::IndexEntry {
            ctime: git2::IndexTime::new(0, 0),
            mtime: git2::IndexTime::new(0, 0),
            dev: 0,
            ino: 0,
            mode: *mode as u32,
            uid: 0,
            gid: 0,
            file_size: content.len() as u32,
            id: git2::Oid::zero(),
            flags: 0,
            flags_extended: 0,
            path: path.as_bytes().to_vec(),
        };
        index.add_frombuffer(&entry, content).expect("add");
    }
    let tree = git
        .find_tree(index.write_tree().expect("tree"))
        .expect("find");
    let sig = Signature::now("t", "t@t").expect("sig");
    git.commit(Some("HEAD"), &sig, &sig, "files", &tree, &[&parent])
        .expect("commit");
}

#[test]
fn stray_agent_files_are_noted_and_do_not_degrade() {
    let e = env();
    let repo = add_demo(&e);
    std::fs::write(e.home.project_dir("demo").join("agents/README.md"), "stray").expect("write");
    commit_entries(&repo, &[(".factory/agents/README.md", b"stray", 0o100644)]);
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(
        out.contains("note: ignored agent file README.md: names must be factory-<name>.md"),
        "{out}"
    );
    assert!(!out.contains("degraded"), "{out}");
    assert!(out.contains("problems: none"), "{out}");
    assert!(
        !out.contains("agent files: README.md") && !out.contains(", README.md"),
        "{out}"
    );
}

#[test]
fn a_committed_symlink_override_degrades_the_project() {
    let e = env();
    let repo = add_demo(&e);
    commit_entries(
        &repo,
        &[(".factory/override.toml", b"/etc/passwd", 0o120000)],
    );
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(out.contains("degraded"), "{out}");
    assert!(out.contains("not a regular file"), "{out}");
}

#[test]
fn a_committed_symlink_agent_file_degrades_the_project() {
    let e = env();
    let repo = add_demo(&e);
    commit_entries(
        &repo,
        &[(
            ".factory/agents/factory-builder.md",
            b"/etc/passwd",
            0o120000,
        )],
    );
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(out.contains("degraded"), "{out}");
    assert!(out.contains("not a regular file"), "{out}");
}

#[test]
fn show_prints_the_version_after_the_project_line() {
    let e = env();
    add_demo(&e);
    let out = run(&e, &["show", "demo"]).expect("show");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "project: demo", "{out}");
    assert_eq!(
        lines[1],
        format!("version: {}", factory_core::version::FACTORY_VERSION),
        "{out}"
    );
}

#[test]
fn disabled_show_prints_the_version_after_the_project_line() {
    let e = env();
    let repo = add_demo(&e);
    std::fs::remove_dir_all(&repo).expect("rm");
    let out = run(&e, &["show", "demo"]).expect("show");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "project: demo", "{out}");
    assert_eq!(
        lines[1],
        format!("version: {}", factory_core::version::FACTORY_VERSION),
        "{out}"
    );
    assert!(out.contains("disabled: repo path is missing"), "{out}");
}

#[test]
fn show_of_a_project_with_a_missing_repo_is_disabled_like_list() {
    let e = env();
    let repo = add_demo(&e);
    std::fs::remove_dir_all(&repo).expect("rm");
    let out = run(&e, &["show", "demo"]).expect("show succeeds");
    assert!(out.contains("disabled: repo path is missing"), "{out}");
    assert!(out.contains("project: demo"), "{out}");
    assert!(run(&e, &["list"])
        .expect("list")
        .contains("demo  disabled: repo path is missing"));
}

#[test]
fn remove_of_a_broken_project_needs_force() {
    let e = env();
    add_demo(&e);
    std::fs::write(
        e.home.project_dir("demo").join("project.toml"),
        "this is = = broken",
    )
    .expect("write");
    let err = run(&e, &["remove", "demo"])
        .expect_err("refused")
        .to_string();
    assert!(err.contains("--force"), "{err}");
    assert!(e.home.project_dir("demo").exists());
    run(&e, &["remove", "demo", "--force"]).expect("forced");
    assert!(!e.home.project_dir("demo").exists());
    assert!(
        run(&e, &["remove", "demo", "--force"]).is_err(),
        "an unknown project is still an error"
    );
}

#[test]
fn remove_prunes_worktree_registrations_and_leaves_job_branches() {
    use factory_git::{JobRef, Repo};
    let e = env();
    let repo_path = add_demo(&e);
    let worktrees = e.home.project_dir("demo").join("worktrees");
    let repo = Repo::open(&repo_path)
        .expect("open")
        .with_worktrees_dir(worktrees.clone());
    let valid = repo
        .create_worktree(&JobRef {
            id: "001".into(),
            slug: "valid".into(),
            project: None,
        })
        .expect("wt");
    let stale = repo
        .create_worktree(&JobRef {
            id: "002".into(),
            slug: "stale".into(),
            project: None,
        })
        .expect("wt");
    std::fs::remove_dir_all(&stale.path).expect("stale folder gone");
    let out = run(&e, &["remove", "demo"]).expect("remove");
    assert!(out.contains("pruned 2 worktree registration(s)"), "{out}");
    assert!(
        out.contains("factory/001-valid") && out.contains("factory/002-stale"),
        "{out}"
    );
    assert!(!e.home.project_dir("demo").exists());
    assert!(!valid.path.exists());
    let raw = Repository::open(&repo_path).expect("open");
    assert!(raw.worktrees().expect("worktrees").is_empty());
    assert!(
        raw.find_branch("factory/001-valid", git2::BranchType::Local)
            .is_ok(),
        "branches are never deleted"
    );
    assert!(raw
        .find_branch("factory/002-stale", git2::BranchType::Local)
        .is_ok());
}

#[test]
fn show_reads_the_override_from_the_base_tip_not_from_head() {
    let e = env();
    let repo = add_demo(&e);
    commit_entries(
        &repo,
        &[(
            ".factory/override.toml",
            b"[[checks]]\npaths = [\"**\"]\ncommands = [\"cargo test --workspace\"]\n",
            0o100644,
        )],
    );
    let git = Repository::open(&repo).expect("open");
    let head = git.head().expect("head").peel_to_commit().expect("commit");
    git.branch("side", &head, false).expect("branch");
    git.set_head("refs/heads/side").expect("set head");
    git.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .expect("checkout");
    commit_entries(
        &repo,
        &[(
            ".factory/override.toml",
            b"risk_paths = [\"docs/**\"]\n",
            0o100644,
        )],
    );
    assert_eq!(git.head().expect("head").shorthand(), Some("side"));
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(
        out.contains("would be rejected"),
        "the base branch override must win:\n{out}"
    );
}

#[test]
fn remove_is_refused_while_the_project_lease_is_held_even_with_force() {
    use factory_engine::{acquire_project_lease, now_secs};
    let e = env();
    add_demo(&e);
    let state = e.home.project_dir("demo").join("state");
    let wait = std::time::Duration::from_secs(5);
    acquire_project_lease(&state, "001", "someone-else", 600.0, now_secs(), wait).expect("lease");
    for args in [&["remove", "demo"][..], &["remove", "demo", "--force"][..]] {
        let err = run(&e, args).expect_err("busy").to_string();
        assert!(
            err.contains("busy")
                && err.contains("cancel 001 --force")
                && err.contains("project.lease"),
            "{err}"
        );
        assert!(e.home.project_dir("demo").exists());
    }
    // A dead driver's lease does not block the removal.
    std::fs::remove_file(state.join("project.lease")).expect("rm");
    acquire_project_lease(
        &state,
        "001",
        "driver-4294967000-1",
        600.0,
        now_secs(),
        wait,
    )
    .expect("lease");
    run(&e, &["remove", "demo", "--force"]).expect("removed");
    assert!(!e.home.project_dir("demo").exists());
}

#[test]
fn add_writes_the_version_marker() {
    let e = env();
    add_demo(&e);
    assert_eq!(
        factory_core::version::read_marker(&e.home).expect("read"),
        Some(factory_core::version::FACTORY_VERSION.to_string())
    );
}

#[test]
fn a_refused_add_writes_no_marker() {
    let e = env();
    let plain = e.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).expect("mkdir");
    run(&e, &["add", s(&plain), "--preset", "rust", "--name", "p"]).expect_err("refused");
    assert!(!e.home.version_file().exists());
}

#[test]
fn add_keeps_a_newer_marker() {
    let e = env();
    std::fs::create_dir_all(&e.home.dir).expect("mkdir");
    std::fs::write(e.home.version_file(), "99.0.0\n").expect("marker");
    add_demo(&e);
    assert_eq!(
        std::fs::read_to_string(e.home.version_file()).expect("read"),
        "99.0.0\n"
    );
}

#[test]
fn add_succeeds_with_a_note_when_the_marker_cannot_be_written() {
    let e = env();
    std::fs::create_dir_all(e.home.version_file()).expect("mkdir");
    let repo = make_repo(e.tmp.path(), "r1", "main");
    let out = run(
        &e,
        &[
            "add",
            s(&repo),
            "--preset",
            "rust",
            "--name",
            "demo",
            "--base",
            "main",
        ],
    )
    .expect("add");
    assert!(out.contains("added project demo"), "{out}");
    assert!(out.contains("note: version marker not written:"), "{out}");
    assert!(run(&e, &["list"])
        .expect("list")
        .starts_with("demo rust main"));
}

/// A repo with committed `apps/web/w.txt` and `apps/api/x.txt` files.
fn make_monorepo(e: &Env) -> PathBuf {
    let repo = make_repo(e.tmp.path(), "mono", "main");
    let r = Repository::open(&repo).expect("open");
    for (dir, file) in [("apps/web", "w.txt"), ("apps/api", "x.txt")] {
        std::fs::create_dir_all(repo.join(dir)).expect("mkdir");
        std::fs::write(repo.join(dir).join(file), "x").expect("write");
    }
    let mut index = r.index().expect("index");
    index
        .add_all(["apps"], git2::IndexAddOption::DEFAULT, None)
        .expect("add");
    let tree = r
        .find_tree(index.write_tree().expect("tree"))
        .expect("find");
    let sig = Signature::now("t", "t@t").expect("sig");
    let parent = r.head().expect("head").peel_to_commit().expect("commit");
    r.commit(Some("HEAD"), &sig, &sig, "apps", &tree, &[&parent])
        .expect("commit");
    repo
}

#[test]
fn add_accepts_a_subfolder() {
    let e = env();
    let repo = make_monorepo(&e);
    let web = repo.join("apps/web");
    let out = run(&e, &["add", s(&web), "--preset", "rust"]).expect("add");
    assert!(out.contains("added project web "), "{out}");
    assert!(out.contains(" in apps/web"), "{out}");
    let text = std::fs::read_to_string(e.home.project_dir("web").join("project.toml"))
        .expect("project.toml");
    assert!(text.contains("subpath = \"apps/web\""), "{text}");
    let canon = std::fs::canonicalize(&repo).expect("canon");
    assert!(
        text.contains(&format!("repo = {:?}", canon.display().to_string())),
        "{text}"
    );
    let listed = run(&e, &["list"]).expect("list");
    assert!(listed.contains("apps/web"), "{listed}");
    let shown = run(&e, &["show", "web"]).expect("show");
    assert!(shown.contains("subpath: apps/web"), "{shown}");
}

#[test]
fn add_refuses_overlap_and_root_after_subfolder() {
    let e = env();
    let repo = make_monorepo(&e);
    run(&e, &["add", s(&repo.join("apps/web")), "--preset", "rust"]).expect("add web");
    let err = run(&e, &["add", s(&repo), "--preset", "rust", "--name", "root"])
        .expect_err("root after subfolder")
        .to_string();
    let canon = std::fs::canonicalize(&repo).expect("canon");
    let web = canon.join("apps/web");
    let expected = format!(
        "project web already covers {}, inside {}",
        web.display(),
        canon.display()
    );
    assert!(err.ends_with(&expected), "{err}");
    assert!(err.starts_with("config error: "), "{err}");
    std::fs::create_dir_all(repo.join("apps/web/x")).expect("mkdir");
    let err = run(
        &e,
        &[
            "add",
            s(&repo.join("apps/web/x")),
            "--preset",
            "rust",
            "--name",
            "x",
        ],
    )
    .expect_err("inside subfolder")
    .to_string();
    let expected = format!("project web already covers {}", web.join("x").display());
    assert!(err.ends_with(&expected), "{err}");
}

#[test]
fn list_shows_subfolder_project_disabled_when_folder_is_gone() {
    let e = env();
    let repo = make_monorepo(&e);
    run(&e, &["add", s(&repo.join("apps/web")), "--preset", "rust"]).expect("add");
    std::fs::remove_dir_all(repo.join("apps/web")).expect("rm");
    let out = run(&e, &["list"]).expect("list");
    assert!(
        out.contains("web  disabled: project folder is missing"),
        "{out}"
    );
}

#[test]
fn show_of_a_subfolder_project_with_a_missing_folder_is_disabled() {
    let e = env();
    let repo = make_monorepo(&e);
    run(&e, &["add", s(&repo.join("apps/web")), "--preset", "rust"]).expect("add");
    std::fs::remove_dir_all(repo.join("apps/web")).expect("rm");
    let out = run(&e, &["show", "web"]).expect("show succeeds");
    assert!(out.contains("disabled: project folder is missing"), "{out}");
    assert!(out.contains("subpath: apps/web"), "{out}");
}

#[test]
fn a_registered_subfolder_repo_path_names_the_top_folder_rule() {
    let e = env();
    let repo = make_monorepo(&e);
    run(&e, &["add", s(&repo.join("apps/api")), "--preset", "rust"]).expect("add");
    let canon = std::fs::canonicalize(&repo).expect("canon");
    let file = e.home.project_dir("api").join("project.toml");
    let text = std::fs::read_to_string(&file).expect("read");
    let text: String = text
        .lines()
        .filter(|l| !l.starts_with("subpath"))
        .map(|l| {
            if l.starts_with("repo") {
                format!("repo = {:?}", canon.join("apps/api").display().to_string())
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(&file, text).expect("write");
    let reason = format!(
        "disabled: {} is not the top folder of a git repository",
        canon.join("apps/api").display()
    );
    let shown = run(&e, &["show", "api"]).expect("show");
    assert!(shown.contains(&reason), "{shown}");
    let listed = run(&e, &["list"]).expect("list");
    assert!(listed.contains(&reason), "{listed}");
}

#[test]
fn remove_of_a_subfolder_project_lists_only_its_own_branches() {
    let e = env();
    let repo = make_monorepo(&e);
    run(&e, &["add", s(&repo.join("apps/web")), "--preset", "rust"]).expect("add web");
    let git = Repository::open(&repo).expect("open");
    let head = git.head().expect("head").peel_to_commit().expect("commit");
    for name in ["factory/web/001-a", "factory/api/002-b", "factory/003-top"] {
        git.branch(name, &head, false).expect("branch");
    }
    let out = run(&e, &["remove", "web"]).expect("remove");
    assert!(out.contains("factory/web/001-a"), "{out}");
    assert!(!out.contains("factory/api/002-b"), "{out}");
    assert!(!out.contains("factory/003-top"), "{out}");
}

#[test]
fn which_resolves_the_deepest_project() {
    let e = env();
    let repo = make_monorepo(&e);
    run(&e, &["add", s(&repo.join("apps/web")), "--preset", "rust"]).expect("add");
    std::fs::create_dir_all(repo.join("apps/web/src")).expect("mkdir");
    let out = run(&e, &["which", s(&repo.join("apps/web/src"))]).expect("which");
    assert_eq!(out, "web");
}

/// Adds `lines` to the settings of the demo project.
fn add_settings(e: &Env, lines: &str) {
    let file = e.home.project_dir("demo").join("project.toml");
    let text = std::fs::read_to_string(&file).expect("read").replacen(
        "[settings]\n",
        &format!("[settings]\n{lines}"),
        1,
    );
    std::fs::write(&file, text).expect("write");
}

/// Points the demo project at `key` with the API key allowed.
fn use_key_file(e: &Env, key: &Path) {
    add_settings(
        e,
        &format!(
            "allow_api_key = true\napi_key_file = \"{}\"\n",
            key.display()
        ),
    );
}

#[test]
fn project_show_reports_a_bad_notion_token_file() {
    let e = env();
    add_demo(&e);
    let token = e.tmp.path().join("notion.key");
    add_settings(
        &e,
        &format!(
            "intake_source = \"notion\"\nnotion_token_file = \"{}\"\n",
            token.display()
        ),
    );
    let out = run(&e, &["show", "demo"]).expect("show");
    let (_, problems) = out.split_once("problems:").expect("problems");
    assert!(problems.contains("cannot read notion_token_file"), "{out}");
    write_key(&token, "ntn_topsecret\n", 0o644);
    let out = run(&e, &["show", "demo"]).expect("show");
    let (_, problems) = out.split_once("problems:").expect("problems");
    assert!(problems.contains("notion_token_file"), "{out}");
    assert!(problems.contains("run chmod 600"), "{out}");
    assert!(!problems.contains("api_key_file"), "{out}");
    assert!(!out.contains("topsecret"), "{out}");
}

#[test]
fn project_show_ignores_the_notion_token_of_a_github_project() {
    let e = env();
    add_demo(&e);
    let token = e.tmp.path().join("notion.key");
    add_settings(
        &e,
        &format!("notion_token_file = \"{}\"\n", token.display()),
    );
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(!out.contains("cannot read notion_token_file"), "{out}");
}

fn write_key(path: &Path, text: &str, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, text).expect("write key");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod");
}

#[test]
fn show_reports_a_key_file_the_agents_could_not_read() {
    let e = env();
    add_demo(&e);
    let key = e.tmp.path().join("anthropic.env");
    use_key_file(&e, &key);
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(out.contains("cannot read api_key_file"), "{out}");
    write_key(
        &key,
        "# comment\nexport ANTHROPIC_API_KEY=sk-ant-secret\n",
        0o600,
    );
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(out.contains("must hold a single line"), "{out}");
    assert!(
        !out.contains("sk-ant-secret"),
        "the key must never be shown: {out}"
    );
    write_key(&key, "sk-ant-secret\n", 0o644);
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(out.contains("run chmod 600"), "{out}");
}

#[test]
fn show_accepts_a_good_key_file() {
    let e = env();
    add_demo(&e);
    let key = e.tmp.path().join("anthropic.key");
    write_key(&key, "sk-ant-secret\n", 0o600);
    use_key_file(&e, &key);
    let out = run(&e, &["show", "demo"]).expect("show");
    assert!(out.contains("problems: none"), "{out}");
    assert!(!out.contains("sk-ant-secret"), "{out}");
}
