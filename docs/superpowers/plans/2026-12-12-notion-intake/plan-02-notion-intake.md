# Notion intake 2: settings and the token file

> **Spec:** docs/superpowers/specs/2026-12-12-notion-intake-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A project can hold the Notion settings and a private token file, checked when the project file loads.

**Commit:** feat(config): add the Notion intake settings

**Architecture:** The keys are flat fields of `Config`, like every other setting. The one-line key file reader in `factory-agent` becomes public and takes the setting's name for its messages. Until the Notion source exists, the intake command refuses a Notion project, so it can never fall back to the GitHub queue.

**Tech Stack:** Rust, serde, toml.

## Global Constraints

- Run cargo from the repo root with `-j4` and `-p <crate>`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")` and `expect_err`.
- Code comments are short full sentences that end with a period. No emojis.
- Before finishing a task run `cargo fmt -p <crate>` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings` for each crate touched.
- Defaults, copied from the spec: `intake_source = "github"`, `notion_app_property = "App"`, `notion_status_property = "Status"`, `notion_priority_property = "Priority"`, `notion_priorities = ["P0", "P1", "P2"]`, `notion_status_ready = "Ready"`, `notion_status_running = "Building"`, `notion_status_done = "Done"`, `notion_status_failed = "Needs attention"`, `notion_status_backlog = "Backlog"`, `notion_trusted = []`. `notion_token_file`, `notion_data_source` and `notion_app` are unset.
- The repo override file still only sets `risk_paths` and `checks`.
- No message ever holds the token.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-core/src/config.rs` | the fields, defaults, validation and `notion_token_path` |
| `crates/factory-core/src/settings_block.rs` | the commented settings block |
| `crates/factory-agent/src/claude.rs`, `child.rs`, `lib.rs` | the shared reader and `Secret` |
| `crates/factory-cli/src/project.rs` | the token file problem in `factory project show` |
| `crates/factory-cli/src/intake.rs` | the refusal until the source exists |
| `docs/reference/project-toml-reference.md` | one row per key |

## Review Focus

1. A project that turns Notion on before the source exists must not work the GitHub queue. Pinned by `a_notion_project_never_runs_the_github_queue`.
2. Two status settings with the same name would loop a card forever. Pinned by the `notion_status_done = "ready"` case of `bad_notion_settings_are_config_errors`.
3. A user prepares the settings with `intake = false` first. Half-filled settings must load. Pinned by `notion_settings_may_be_incomplete_while_intake_is_off`.
4. A token file that others can read is refused, and the message names `notion_token_file`, not `api_key_file`. Pinned by `project_show_reports_a_bad_notion_token_file`.
5. A committed repo file must not be able to point the factory at another database. Pinned by `the_repo_override_cannot_set_notion_keys`.

---

### Task 1: The settings

**Files:**
- Modify: `crates/factory-core/src/config.rs`, `crates/factory-core/src/settings_block.rs`
- Modify: `crates/factory-cli/src/intake.rs`
- Modify: `docs/reference/project-toml-reference.md` ("Merge and tickets" table)
- Test: unit tests in `config.rs` and `resolve.rs`, `crates/factory-cli/tests/intake_cmd.rs`, `crates/factory-cli/tests/project_toml_reference.rs` (existing)

**Interfaces:**
- Consumes: `normalize_notion_id(raw: &str) -> Option<String>`, `expand_home`.
- Produces, on `Config`: `intake_source: String`, `notion_token_file: Option<String>`, `notion_data_source: Option<String>`, `notion_app: Option<String>`, `notion_trusted: Vec<String>`, `notion_app_property: String`, `notion_status_property: String`, `notion_priority_property: String`, `notion_priorities: Vec<String>`, `notion_status_ready: String`, `notion_status_running: String`, `notion_status_done: String`, `notion_status_failed: String`, `notion_status_backlog: String`; `pub fn uses_notion(&self) -> bool`; `pub fn notion_token_path(&self) -> Option<PathBuf>`, expanded as `api_key_path` does.

- [ ] **Step 1: Read** `Config::parse`, `api_key_path`, the tests `intake_settings_have_the_documented_defaults` and `bad_intake_settings_are_config_errors`, `settings_block.rs` around "Issue intake.", and `project_toml_reference.rs`.

- [ ] **Step 2: Write the failing tests** in `config.rs`:

```rust
const NOTION_ON: &str = "intake = true\nintake_source = \"notion\"\nnotion_token_file = \"~/n.key\"\nnotion_data_source = \"d9824bdc-8445-4327-be8b-5b47500af6ce\"\nnotion_app = \"rocket\"\nnotion_trusted = [\"6794760a-1f15-45cd-9c65-0dfe42f5135a\"]\n";

#[test]
fn notion_source_needs_token_data_source_app_and_trusted() {
    assert!(Config::parse(NOTION_ON).expect("complete").uses_notion());
    for key in ["notion_token_file", "notion_data_source", "notion_app", "notion_trusted"] {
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
    let cfg = Config::parse("intake_source = \"notion\"\nnotion_app = \"rocket\"").expect("parses");
    assert!(cfg.uses_notion());
    assert!(!cfg.intake);
}
```

`notion_settings_have_the_documented_defaults` asserts every default of Global Constraints on `Config::default()`. `bad_notion_settings_are_config_errors` loops as `bad_intake_settings_are_config_errors` does, over: `intake_source = "jira"`, `notion_token_file = "n.key"`, `notion_data_source = "abc"`, `notion_trusted = ["alice"]`, `notion_app = " "`, `notion_app_property = ""`, `notion_status_property = ""`, `notion_status_ready = " "`, `notion_priorities = [""]`, `notion_priorities = ["P0", "P0"]`, `notion_status_done = "ready"`. `an_empty_priority_property_is_allowed` parses `notion_priority_property = ""`.

In `resolve.rs`, `the_repo_override_cannot_set_notion_keys`: resolve with `Tip::with_override("notion_data_source = \"d9824bdc84454327be8b5b47500af6ce\"\n")` and assert a problem contains `may only set risk_paths and checks` and `config.notion_data_source` is `None`.

In `tests/intake_cmd.rs`, `a_notion_project_never_runs_the_github_queue`: the `fixture(true)` setup with the config file replaced by `min_free_disk_mb = 0` plus the `NOTION_ON` text; `fx.run(&["intake", "--once"])` gives an error that contains `the Notion source is not available`, `tracker.edits` is empty and `drafter_calls` is 0.

- [ ] **Step 3: Run them to see them fail**

Run: `cargo test -j4 -p factory-core notion`
Expected: FAIL to compile, `no method named 'uses_notion'`.

- [ ] **Step 4: Implement.** Validation messages name the key. Statuses are compared without regard to case, and the names keep their case. Names with surrounding whitespace are refused like blank ones. The required keys are checked only when `intake` is true and the source is Notion. In `settings_block.rs` add a group `"Notion intake."` after "Issue intake.", with `intake_source` first in "Issue intake." and example values for the three unset keys. In the reference, add one row per key with type, default and effect, and say that `intake_label`, `priority_labels` and `intake_trusted` apply to GitHub only. In the CLI, return `CliError::Refused` with `intake: the Notion source is not available in this version` when `cfg.intake && cfg.uses_notion()`, before a driver pass.

- [ ] **Step 5: Run them to see them pass**

Run: `cargo test -j4 -p factory-core`, `cargo test -j4 -p factory-cli --test intake_cmd` and `cargo test -j4 -p factory-cli --test project_toml_reference`
Expected: PASS, 0 failed.

---

### Task 2: The token file

**Files:**
- Modify: `crates/factory-agent/src/child.rs` (`Secret`), `claude.rs` (`read_key_file`, `check_key_file`), `lib.rs`
- Modify: `crates/factory-cli/src/project.rs`
- Test: unit tests in `claude.rs`, `crates/factory-cli/tests/project_cmd.rs`

**Interfaces:**
- Consumes: `Config::uses_notion`, `Config::notion_token_path`.
- Produces:
  - `pub struct Secret` with private content, `pub fn expose(&self) -> &str`, `Clone`, and the `Debug` it has today, which hides the value.
  - `pub fn read_secret_file(path: &Path, setting: &str) -> Result<Secret, AgentError>`. Every message starts as today's, with `setting` in place of `api_key_file`.
  - `check_key_file(path)` keeps its signature and messages.

- [ ] **Step 1: Read** `read_key_file`, its tests, `child.rs` around `Secret`, `failure.rs` (it matches the text `api_key_file`), and the `api_key_file` test near line 1050 of `project_cmd.rs`.

- [ ] **Step 2: Write the failing tests** in `claude.rs`:

```rust
#[cfg(unix)]
#[test]
fn a_secret_file_error_names_the_setting_and_never_the_value() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().expect("tmp");
    let file = dir.path().join("n.key");
    std::fs::write(&file, "ntn_topsecret\n").expect("write");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).expect("mode");
    let err = read_secret_file(&file, "notion_token_file").expect_err("readable").to_string();
    assert!(err.contains("notion_token_file"), "{err}");
    assert!(err.contains("chmod 600"), "{err}");
    assert!(!err.contains("topsecret"), "{err}");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).expect("mode");
    let secret = read_secret_file(&file, "notion_token_file").expect("reads");
    assert_eq!(secret.expose(), "ntn_topsecret");
    assert!(!format!("{secret:?}").contains("topsecret"));
}
```

In `project_cmd.rs`, `project_show_reports_a_bad_notion_token_file`: build the project as the `api_key_file` test does, with `intake_source = "notion"` and a `notion_token_file` that does not exist; assert the output contains `cannot read notion_token_file` under `problems`. `project_show_ignores_the_notion_token_of_a_github_project`: the same file setting with the default source gives no such line.

- [ ] **Step 3: Run them to see them fail**

Run: `cargo test -j4 -p factory-agent secret_file`
Expected: FAIL to compile, `cannot find function 'read_secret_file' in this scope`.

- [ ] **Step 4: Implement** the items above. `read_key_file` calls `read_secret_file(path, "api_key_file")`. `project show` checks the token file whenever `uses_notion()` is true and the path is set, for any `agent_cli`.

- [ ] **Step 5: Run them to see them pass**

Run: `cargo test -j4 -p factory-agent` and `cargo test -j4 -p factory-cli --test project_cmd`
Expected: PASS, 0 failed.

Next plan: docs/superpowers/plans/2026-12-12-notion-intake/plan-03-notion-intake.md
