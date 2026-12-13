# Notion intake 5: commands, results and the guide

> **Spec:** docs/superpowers/specs/2026-12-12-notion-intake-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A user can connect a project to Notion, check the setup, and have `factoryd` build its ready cards.

**Commit:** feat(cli): run and check the Notion queue

**Architecture:** The intake command picks the source from the settings. `--check` is a read-only report made in the engine and printed by the CLI. `factoryd` learns the card result lines. The guide walks a user from a new Notion connection to a first built card.

**Tech Stack:** Rust, clap, Markdown.

## Global Constraints

- Run cargo from the repo root with `-j4` and `-p <crate>`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")` and `expect_err`.
- Code comments are short full sentences that end with a period. No emojis.
- Before finishing a task run `cargo fmt -p <crate>` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings` for each crate touched.
- No `Cargo.toml` changes. `tiny_http` is already a dev dependency of `factory-cli`.
- `--check` and `--dry-run` never change a card, a board or a file.
- Output lines, from the spec: `would pick card <12 hex>: ...`, `merged card <12 hex> as job 001`, `failed card <12 hex>: <code>`, `no card`. GitHub lines do not change.
- Text from Notion that reaches a terminal has no control characters.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-supervisor/src/supervisor.rs` | `classify` for card lines |
| `crates/factory-engine/src/notion/check.rs` (new) | the `--check` report |
| `crates/factory-cli/src/cli.rs`, `commands.rs`, `intake.rs` | source choice, `--check`, output |
| `crates/factory-cli/tests/notion_cmd.rs` (new) | command tests |
| `docs/guides/notion-intake.md` (new) and the docs listed below | the guide and the reference text |

## Review Focus

1. A card title with terminal escape codes must not change the user's terminal. Pinned by `a_card_title_is_printed_without_control_characters`.
2. A user runs `--check` before knowing any user id. An empty trusted list must still list the editors. Pinned by `intake_check_works_with_no_trusted_ids`.
3. The token may not read user names. The check must print the id and go on. Pinned by `an_unreadable_user_name_prints_the_id`.
4. An idle Notion project is polled every 15 minutes. `no card` must not count as a failed run. Pinned by `card_result_lines_are_classified`.
5. A wrong token must give a clear message and no stack of retries. Pinned by `intake_check_reports_a_refused_token`.

---

### Task 1: The command and its result lines

**Files:**
- Modify: `crates/factory-supervisor/src/supervisor.rs` (`classify` and its tests)
- Modify: `crates/factory-cli/src/intake.rs`, `crates/factory-cli/src/commands.rs` (`CliCtx`), `crates/factory-cli/src/cli.rs` (help text)
- Create: `crates/factory-cli/tests/notion_cmd.rs`
- Modify: `crates/factory-cli/tests/intake_cmd.rs` (remove `a_notion_project_never_runs_the_github_queue`)

**Interfaces:**
- Consumes: `run_intake`, `GithubSource`, `NotionSource`, `NotionClient::{new, with_base}`, `read_secret_file`, `Config::{uses_notion, notion_token_path}`.
- Produces: `CliCtx.notion: Option<Arc<NotionClient>>` with `pub fn with_notion(self, client: Arc<NotionClient>) -> CliCtx`, used by tests; `fn notion_client(ctx: &CliCtx, cfg: &Config) -> Result<Arc<NotionClient>, CliError>` in `intake.rs`, which reads the token file when no client is injected. The engine side sits behind the `WorkSource` port.

- [ ] **Step 1: Read** `classify` and `classify_reads_an_intake_end`, `crates/factory-cli/src/intake.rs`, `CliCtx`, and `tests/intake_cmd.rs`.

- [ ] **Step 2: Write the failing tests.** In `supervisor.rs`:

```rust
#[test]
fn card_result_lines_are_classified() {
    for line in ["merged card 5b47500af6ce as job 001", "no card"] {
        assert_eq!(classify(&format!("{line}\n"), "", Some(Some(0))), Outcome::Merged, "{line}");
    }
    assert_eq!(
        classify("failed card 5b47500af6ce: card-too-long\n", "", Some(Some(0))),
        Outcome::NeedsHuman { reason: "card 5b47500af6ce: card-too-long".into() }
    );
    assert!(matches!(classify("failed cardboard\n", "", Some(Some(0))), Outcome::Failed { .. }));
}
```

In `tests/notion_cmd.rs`, with a small `tiny_http` server like `FakeNotion` of the engine tests (load that file with `#[path = "../../factory-engine/tests/common/notion.rs"] mod notion;`) and the `Refuser` runner copied from `intake_cmd.rs`:

| Test | Assertions |
|---|---|
| `a_notion_project_picks_a_card` | `intake --dry-run` prints a line that starts `would pick card 5b47500af6ce: `; only reads were sent |
| `a_refused_draft_prints_the_card_and_code` | `intake --once` prints `failed card 5b47500af6ce: draft-refused`, and the GitHub tracker saw no call |
| `no_ready_card_prints_no_card` | an empty query prints `no card` |
| `a_missing_token_file_is_an_error_before_any_call` | no injected client and a path that does not exist: the error contains `cannot read notion_token_file` |
| `intake_off_needs_no_token` | `intake = false` with the Notion source prints `intake is off` |

- [ ] **Step 3: Run them to see them fail**

Run: `cargo test -j4 -p factory-supervisor card_result` and `cargo test -j4 -p factory-cli --test notion_cmd`
Expected: FAIL, `no card` is classified as `Failed`, and `no method named 'with_notion'`.

- [ ] **Step 4: Implement.** `classify` accepts `failed ` followed by `#` or `card `. The command returns `intake is off` before it reads the token. Remove the "not available" refusal. The `intake` help text says it builds one labelled GitHub issue or one ready Notion card.

- [ ] **Step 5: Run them to see them pass**

Run: `cargo test -j4 -p factory-supervisor` and `cargo test -j4 -p factory-cli`
Expected: PASS, 0 failed.

---

### Task 2: factory intake --check

**Files:**
- Create: `crates/factory-engine/src/notion/check.rs`
- Modify: `crates/factory-engine/src/notion/mod.rs`, `crates/factory-engine/src/lib.rs`
- Modify: `crates/factory-cli/src/cli.rs`, `commands.rs`, `intake.rs`
- Test: `crates/factory-cli/tests/notion_cmd.rs`

**Interfaces:**
- Consumes: `setup_problems`, `order_ready`, `is_trusted`, `NotionClient::{schema, query, user_name}`, `notion_client`.
- Produces: `pub struct CheckReport { pub lines: Vec<String>, pub ok: bool }` and `pub fn check_setup(cfg: &Config, client: &NotionClient) -> CheckReport`; the flag `--check` on `factory intake`, which conflicts with `--once` and `--dry-run`. It reads only, through the same client as the `WorkSource` port's Notion source.

- [ ] **Step 1: Read** `notion/pick.rs`, `crates/factory-cli/src/cli.rs` around `Intake`, and section 8 of the spec.

- [ ] **Step 2: Write the failing tests** in `tests/notion_cmd.rs`:

```rust
#[test]
fn intake_check_lists_ready_cards_and_editors() {
    let server = FakeNotion::start(vec![
        Reply::json(200, schema_json()),
        Reply::json(200, json!({"results": [
            page_json(PAGE, "Add a button", "Ready", "rocket", EDITOR),
            page_json(OTHER, "Export to CSV", "Ready", "rocket", STRANGER),
        ], "has_more": false, "next_cursor": null})),
        Reply::json(200, json!({"object": "user", "name": "Alice"})),
        Reply::json(200, json!({"object": "user", "name": "Bob"})),
    ]);
    let fx = notion_fixture(&server, "");
    let out = fx.run(&["intake", "--check"]).expect("check");
    assert_eq!(out, format!(
        "setup: ok\nready cards for rocket: 2\n\
         - Add a button: last edited by Alice ({EDITOR}), would be taken\n\
         - Export to CSV: last edited by Bob ({STRANGER}), last editor is not trusted"
    ));
    assert!(server.seen().iter().all(|s| s.method == "GET" || s.url.ends_with("/query")));
}
```

`page_json` gives both cards the same time, so the order is by id: `PAGE`, then `OTHER`. `notion_fixture(&server, extra)` is the helper of the command tests: the complete Notion settings with `EDITOR` as the trusted id, the lines of `extra` replacing the same keys, and an injected client for the server.

| Test | Assertions |
|---|---|
| `intake_check_works_with_no_trusted_ids` | `intake = false` and no `notion_trusted`: exit is ok, the card line names the editor and `last editor is not trusted` |
| `intake_check_names_missing_settings_and_changes_nothing` | `intake = false` and no `notion_app`: an error with `problem: notion_app is not set`, and the server saw nothing |
| `intake_check_names_a_missing_status_option` | the schema has no `Done`: an error with a `problem:` line that names `Done` |
| `intake_check_reports_a_refused_token` | 401: an error with `problem: Notion replied 401`, 1 request, no token in the text |
| `intake_check_refuses_a_github_project` | an error with `intake --check needs intake_source = "notion"` |
| `an_unreadable_user_name_prints_the_id` | the user reply is 403: the line has `last edited by <id>` and the check goes on |
| `a_card_title_is_printed_without_control_characters` | title `Red\u{1b}[31m\nline` prints as `Red [31m line` |
| `no_ready_cards_is_not_a_problem` | `setup: ok\nready cards for rocket: 0` |

- [ ] **Step 3: Run them to see them fail**

Run: `cargo test -j4 -p factory-cli --test notion_cmd check`
Expected: FAIL, `unexpected argument '--check' found`.

- [ ] **Step 4: Implement.** Missing settings are reported before any call, one `problem: <key> is not set` line each, for the token file, the data source and the app. A control character or line break in a title or name becomes a space, runs of spaces become one, and a title is cut to 80 characters. Each editor is looked up once. When `ok` is false, the CLI returns the lines as `CliError::Refused`, so the exit code is not zero.

- [ ] **Step 5: Run them to see them pass**

Run: `cargo test -j4 -p factory-cli --test notion_cmd` and `cargo test -j4 -p factory-engine`
Expected: PASS, 0 failed.

---

### Task 3: The guide and the reference docs

**Files:**
- Create: `docs/guides/notion-intake.md`
- Modify: `docs/README.md`, `docs/superpowers/README.md`, `docs/reference/software-factory.md` (Issue intake), `docs/reference/factory-admin-manual.md`, `docs/guides/factory-user-guide.md` (the `factory intake` sections), `CLAUDE.md` (the trait count and list, `WorkSource`)
- Create: `crates/factory-cli/tests/notion_guide.rs`

**Interfaces:**
- Consumes: the settings keys and the `--check` output.
- Produces: `docs/guides/notion-intake.md`.

- [ ] **Step 1: Read** `docs/guides/getting-started.md` for its style, the two `factory intake` sections of the user guide, and sections 2, 5 and 9 of the spec.

- [ ] **Step 2: Write the failing test** in `notion_guide.rs`, reading files as `preset_docs.rs` does:

```rust
#[test]
fn the_notion_guide_covers_the_setup_and_the_card_template() {
    let guide = read("docs/guides/notion-intake.md");
    for needle in [
        "intake_source = \"notion\"", "notion_token_file", "chmod 600", "notion_data_source",
        "notion_app", "notion_trusted", "factory intake --check", "insert comments",
        "What:", "Why:", "Done when:", "Leave out:",
        "card-unsupported-content", "card-too-long",
        "nobody approves the spec or the plans before the build",
        "## What the token can reach",
        "the builder runs as your user and could read the token file",
        "share only the task database with the connection",
    ] {
        assert!(guide.contains(needle), "the guide lacks {needle:?}");
    }
    assert!(read("docs/README.md").contains("guides/notion-intake.md"));
    assert!(read("docs/superpowers/README.md").contains("2026-12-12-notion-intake-design.md"));
}

#[test]
fn the_toml_example_of_the_guide_is_valid() {
    let guide = read("docs/guides/notion-intake.md");
    let block = guide.split("```toml\n").nth(1).and_then(|r| r.split("```").next()).expect("toml block");
    let cfg = factory_core::Config::parse(block).expect("the example parses");
    assert!(cfg.intake && cfg.uses_notion());
}
```

- [ ] **Step 3: Run it to see it fail**

Run: `cargo test -j4 -p factory-cli --test notion_guide`
Expected: FAIL, `docs/guides/notion-intake.md` does not exist.

- [ ] **Step 4: Write the guide** in this order: what it does and the card flow; create the Notion connection with the capabilities read, update and insert content, insert comments, and read user information without email, then share the database with it; the fields `App`, `Status` and `Priority` and their options; the token file; the settings as one `toml` block; finding your user id with `--check`; a manual test with one small card, where an untrusted person then edits the text of a second ready card and `--check` must show that person as the last editor; what happens between Ready and Done, with the sentence the test names; the section `What the token can reach` with every point that section 9 of the spec lists for it; the card template from section 9 of the spec; the reason codes in a table with what to do; limits, such as edits after the claim, images and linked pages, and that Done means merged locally and not pushed. Then update the other docs: one paragraph in `software-factory.md`, the flag in the manual and the user guide, and a row in each index.

- [ ] **Step 5: Run the doc tests**

Run: `cargo test -j4 -p factory-cli`
Expected: PASS, 0 failed.

Next plan: none
