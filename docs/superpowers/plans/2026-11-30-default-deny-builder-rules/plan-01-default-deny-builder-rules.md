# Default-Deny Builder Rules Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **Spec:** docs/superpowers/specs/2026-11-30-default-deny-builder-rules-design.md

> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** Derive builder allow rules as command prefixes instead of whole programs, give presets the extra rules they need and show the result in `factory project show`.

**Commit:** feat(permissions): derive command prefix rules

**Architecture:** A pure function in `factory-engine/src/permissions.rs` turns one check command into a prefix or nothing; `builder_allowed_tools` keeps its signature and order. The presets gain `builder_allow` lists, and `factory project show` prints the rules by calling `builder_allowed_tools`. The logic is pure string work, so it needs no port.

**Tech Stack:** Rust, TOML presets, Markdown docs.

## Global Constraints

- A missing or broken config stays fail-closed: the base list only.
- Config text reaches `--allowedTools` only after the word and character checks. Allowed characters: ASCII letters, digits and `_ - . / = @ : + %`.
- The base list, the deny rules, the file guard, reviewer, KB and Codex runs do not change.
- No preset allows a `run` command such as `cargo run` or `go run` beyond what its checks name.
- No new crate dependency. `factory-core` keeps no I/O dependencies.
- cargo commands are per crate with `-j4`, never `--workspace` or `--all`, never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")`. No `#[allow(...)]`.
- Comments are short full sentences that end with a period.

## Review Focus

1. A command with a flag after a whole-tree target, such as `go test ./... -race`: the user expects `go test`. Pinned by `trailing_flags_and_trees_trim_together`.
2. A command with extra spaces, such as `  cargo   test  `: the user expects the rule `cargo test`. Pinned by `extra_whitespace_collapses`.
3. A banned program given by path later in a command, such as `poetry run /bin/rm x`: the user expects no rule. Pinned by `a_later_banned_word_derives_nothing`.
4. A script path with arguments, such as `./scripts/test.sh x`: the user expects the whole command, not the bare script. Pinned by `script_path_program_keeps_its_path`.
5. A project that sets its own `builder_allow`: the user expects `project show` to list that list and none of the preset extras. Pinned by `project_show_lists_a_project_builder_allow_in_place_of_the_preset`.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-engine/src/permissions.rs` | the prefix rule and its tests |
| `crates/factory-core/presets/{rust,go,ruby,csharp,node}/config.toml` | preset `builder_allow` |
| `crates/factory-cli/src/project.rs`, `tests/project_cmd.rs` | the `builder commands:` block |
| `docs/reference/software-factory.md`, `project-toml-reference.md`, `docs/guides/factory-user-guide.md` | docs |
| `crates/factory-cli/tests/agent_lint.rs` | pinned doc phrases |

### Task 1: The prefix rule

**Files:**
- Modify: `crates/factory-engine/src/permissions.rs`
- Test: its tests module

**Interfaces:**
- Consumes: `factory_core::{builder_program_ok, is_env_assignment, NEVER_ALLOWED_PROGRAMS}`, `BASE_PROGRAMS`.
- Produces: `fn rule_of(command: &str) -> Option<String>`, the prefix words joined by one space; `fn derived_rules(config: &Config) -> Vec<String>`, in order of first use without duplicates. They replace `program_of` and `derived_programs`. `NEVER_DERIVED_PROGRAMS` is removed. `builder_allowed_tools` keeps its signature and wraps each rule as `Bash(<rule>:*)`.

- [ ] **Step 1: Read** the spec sections "The prefix rule" and "Testing", and the whole of `permissions.rs`.

- [ ] **Step 2: Write the failing tests**

```rust
#[test]
fn rules_follow_the_prefix_table() {
    let table: [(&str, Option<&str>); 18] = [
        ("cargo test -j4 -p {crate}", Some("cargo test")),
        ("cargo fmt -p {crate} -- --check", Some("cargo fmt")),
        (
            "cargo clippy -j4 --all-targets -- -D warnings",
            Some("cargo clippy -j4 --all-targets -- -D warnings"),
        ),
        ("go vet ./...", Some("go vet")),
        ("gofmt -d .", Some("gofmt -d .")),
        ("node --test", Some("node --test")),
        ("uv run --locked ruff format --check", Some("uv run --locked ruff format")),
        ("python -m pytest", Some("python -m pytest")),
        ("poetry run scripts/check.py", Some("poetry run scripts/check.py")),
        ("bun run test --run --maxWorkers=50%", Some("bun run test")),
        (
            "cargo test -j4 --manifest-path dashboard/Cargo.toml",
            Some("cargo test -j4 --manifest-path dashboard/Cargo.toml"),
        ),
        ("./scripts/test.sh", Some("./scripts/test.sh")),
        ("FOO=1 BAR=2 cargo test", Some("cargo test")),
        ("uv", Some("uv")),
        ("make <target>", None),
        ("cd web && bun test", None),
        ("timeout 600 cargo test", None),
        ("grep -r x", None),
    ];
    for (command, want) in table {
        assert_eq!(rule_of(command).as_deref(), want, "{command}");
    }
}

#[test]
fn trailing_flags_and_trees_trim_together() {
    assert_eq!(rule_of("go test ./... -race").as_deref(), Some("go test"));
}

#[test]
fn extra_whitespace_collapses() {
    assert_eq!(rule_of("  cargo   test  ").as_deref(), Some("cargo test"));
}

#[test]
fn a_later_banned_word_derives_nothing() {
    for command in ["poetry run git status", "bundle exec sh x", "poetry run /bin/rm x"] {
        assert_eq!(rule_of(command), None, "{command}");
    }
}

#[test]
fn a_word_with_a_comma_or_wildcard_derives_nothing() {
    for command in ["tool run a,b", "prettier --check **/*.ts", "tool run \"x\""] {
        assert_eq!(rule_of(command), None, "{command}");
    }
    assert_eq!(rule_of("go test -coverpkg=a,b ./...").as_deref(), Some("go test"));
}

#[test]
fn no_rule_allows_a_banned_word() {
    for name in factory_core::preset::PRESET_NAMES {
        let p = factory_core::preset::embedded(name).expect("preset");
        let cfg = Config::parse(p.config).expect("preset parses");
        for tool in builder_allowed_tools(&cfg) {
            let Some(inner) = tool.strip_prefix("Bash(") else {
                continue;
            };
            let command = inner.trim_end_matches(')').trim_end_matches(":*");
            let words: Vec<&str> = command.split_whitespace().collect();
            for bad in ["commit", "push", "reset", "rm", "curl", "sudo", "sh", "bash"] {
                assert!(!words.contains(&bad), "{name}: {tool} holds {bad}");
            }
            assert!(!words.windows(2).any(|w| w == ["git", "add"]), "{name}: {tool}");
        }
    }
}
```

`no_rule_allows_a_banned_word` replaces `allowlist_never_contains_commit_add_push_rm_curl`.

Update the existing tests to the new rules:

| Test | New expectation |
|---|---|
| `rust_preset_derives_cargo` | last tool is `Bash(cargo test:*)`, found once |
| `go_style_commands_derive_go` | base plus `Bash(go vet:*)`, `Bash(go test:*)` |
| `leading_env_assignment_is_skipped` | base plus `Bash(cargo test:*)` |
| `prose_check_hint_adds_only_a_harmless_rule` | base plus `Bash(run the tests:*)` |
| `script_path_program_keeps_its_path` | base plus `Bash(./scripts/test.sh x:*)` |
| `a_lint_only_program_is_allowed_for_the_builder` | holds `Bash(golangci-lint run:*)` |
| `duplicates_collapse_to_first_position` | base plus `Bash(cargo a:*)`, `Bash(make b:*)`, `Bash(cargo c:*)`, `Bash(make d:*)` |
| `builder_allow_comes_last` | base plus `Bash(cargo t:*)`, `Bash(make:*)` |
| `the_python_preset_grants_only_narrow_uv_rules` | the `uv` rules in order: `uv run --locked pytest`, `uv run --locked ruff format`, `uv run --locked ruff check`, `uv run --locked ruff`, `uv add`, `uv sync` |

Replace `uv_is_never_derived_and_setup_grants_nothing` with `setup_commands_grant_nothing`: with `setup = ["poetry install"]` and no checks, `builder_allowed_tools` equals `base()`.

- [ ] **Step 3: Run them to see the failure**

Run: `cargo test -j4 -p factory-engine permissions`
Expected: compile error `cannot find function 'rule_of' in this scope`.

- [ ] **Step 4: Implement `rule_of` and `derived_rules`**

The order of the checks in `rule_of` is fixed:

1. Split on whitespace and skip the leading `NAME=value` words. Nothing left gives `None`.
2. Cut before the first word that holds `{` or `<`.
3. Pop from the end every word that starts with `-` or equals `.`, `./`, `...` or `./...`.
4. When fewer than two words remain and step 1 left two or more, use the words of step 2. When those are fewer than two, give `None`.
5. Give `None` when the first word fails `builder_program_ok` or is in `BASE_PROGRAMS`.
6. Give `None` when a later word other than exactly `.` has a lowercased basename in `NEVER_ALLOWED_PROGRAMS`.
7. Give `None` when any word holds a disallowed character.

`derived_rules` reads the same commands as today: every rule's `all_commands()`, then `check_hints`. The `NEVER_ALLOWED_PROGRAMS` import is no longer test only.

- [ ] **Step 5: Run the tests**

Run: `cargo test -j4 -p factory-engine`
Expected: all pass, including the new tests.

- [ ] **Step 6: Format and lint** `factory-engine` with `cargo fmt -p factory-engine -- --check` and `cargo clippy -j4 -p factory-engine --all-targets -- -D warnings`.

### Task 2: Preset `builder_allow`

**Files:**
- Modify: `crates/factory-core/presets/rust/config.toml`, `go/config.toml`, `ruby/config.toml`, `csharp/config.toml`, `node/config.toml`
- Test: the tests module of `crates/factory-engine/src/permissions.rs`

**Interfaces:**
- Consumes: `builder_allowed_tools` with prefix rules.
- Produces: the preset rule lists below. The `python` preset does not change.

- [ ] **Step 1: Read** the spec section "Preset `builder_allow`" and the six preset `config.toml` files.

- [ ] **Step 2: Write the failing test**

```rust
#[test]
fn every_preset_derives_its_exact_rules() {
    let table: [(&str, &[&str]); 6] = [
        (
            "rust",
            &[
                "cargo check",
                "cargo test",
                "cargo fmt",
                "cargo clippy",
                "cargo clippy -j4 --all-targets -- -D warnings",
                "cargo add",
            ],
        ),
        (
            "go",
            &[
                "go test", "gofmt -d .", "go vet", "go build", "go get", "go mod tidy",
                "go mod download", "gofmt",
            ],
        ),
        (
            "ruby",
            &[
                "bundle exec rspec",
                "bundle exec rubocop --only Layout",
                "bundle exec rubocop --except Layout",
                "bundle exec rubocop",
                "bundle exec rake test",
                "bundle install",
                "bundle add",
            ],
        ),
        (
            "csharp",
            &["dotnet build", "dotnet test", "dotnet format", "dotnet restore", "dotnet add"],
        ),
        (
            "node",
            &[
                "bun run typecheck", "bun test", "bun run lint", "bun install", "bun add",
                "bun run test", "bun run format:check",
            ],
        ),
        (
            "python",
            &[
                "uv run --locked pytest",
                "uv run --locked ruff format",
                "uv run --locked ruff check",
                "uv run --locked ruff",
                "uv add",
                "uv sync",
            ],
        ),
    ];
    assert_eq!(table.len(), factory_core::preset::PRESET_NAMES.len());
    for (name, rules) in table {
        let p = factory_core::preset::embedded(name).expect("preset");
        let cfg = Config::parse(p.config).expect("preset parses");
        let mut got: Vec<String> = builder_allowed_tools(&cfg)
            .into_iter()
            .filter(|t| !base().contains(t))
            .collect();
        let mut want: Vec<String> = rules.iter().map(|r| format!("Bash({r}:*)")).collect();
        got.sort();
        want.sort();
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn real_project_check_shapes_derive_exact_rules() {
    let table = [
        ("bun run --cwd web typecheck", "bun run --cwd web typecheck"),
        ("bun install --cwd web --frozen-lockfile", "bun install --cwd web"),
        ("go test ./...", "go test"),
        ("bun run tsc --noEmit", "bun run tsc"),
        ("bun run check", "bun run check"),
        ("node --test", "node --test"),
    ];
    for (command, want) in table {
        assert_eq!(rule_of(command).as_deref(), Some(want), "{command}");
    }
}
```

- [ ] **Step 3: Run it to see the failure**

Run: `cargo test -j4 -p factory-engine every_preset_derives_its_exact_rules`
Expected: FAIL with the preset name `rust`.

- [ ] **Step 4: Add `builder_allow`** to each of the five files, as a top-level key before the first `[[checks]]` table.

| Preset | Value |
|---|---|
| rust | `["Bash(cargo add:*)"]` |
| go | `["Bash(go get:*)", "Bash(go mod tidy:*)", "Bash(go mod download:*)", "Bash(gofmt:*)"]` |
| ruby | `["Bash(bundle exec rake test:*)", "Bash(bundle install:*)", "Bash(bundle add:*)"]` |
| csharp | `["Bash(dotnet restore:*)", "Bash(dotnet add:*)"]` |
| node | `["Bash(bun install:*)", "Bash(bun add:*)", "Bash(bun run test:*)", "Bash(bun run format:check:*)"]` |

- [ ] **Step 5: Run the tests**

Run: `cargo test -j4 -p factory-engine`, `cargo test -j4 -p factory-core`, `cargo test -j4 -p factory-cli`
Expected: all pass, including the 2 new tests.

- [ ] **Step 6: Format and lint** `factory-engine` and `factory-core`.

### Task 3: `project show` and docs

**Files:**
- Modify: `crates/factory-cli/src/project.rs`, `docs/reference/software-factory.md`, `docs/reference/project-toml-reference.md`, `docs/guides/factory-user-guide.md`, `crates/factory-cli/tests/agent_lint.rs`
- Test: `crates/factory-cli/tests/project_cmd.rs`

**Interfaces:**
- Consumes: `factory_engine::builder_allowed_tools(&Config) -> Vec<String>`.
- Produces: a `builder commands:` block in `factory project show`, after the settings lines and before the notes.

- [ ] **Step 1: Read** the spec sections "`factory project show`" and "Docs", `show` in `project.rs`, `add_demo` in `project_cmd.rs`, and the doc phrase tests in `agent_lint.rs` (`reference_documents_the_builder_permission_keys`, `software_factory_doc_describes_builder_permissions`).

- [ ] **Step 2: Write the failing tests** in `project_cmd.rs`.

```rust
fn add_setting(e: &Env, line: &str) {
    let file = e.home.project_dir("demo").join("project.toml");
    let text = std::fs::read_to_string(&file)
        .expect("read")
        .replacen("[settings]\n", &format!("[settings]\n{line}\n"), 1);
    std::fs::write(file, text).expect("write");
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
    assert!(out.contains("builder commands:\nnot used by codex"), "{out}");
}
```

In `show_reports_a_missing_base_branch_as_degraded` add `assert!(!out.contains("builder commands"), "{out}");`.

If `add_demo` writes no `[settings]\n` line, make `add_setting` insert the line in the table that `add_demo` does write.

- [ ] **Step 3: Run them to see the failure**

Run: `cargo test -j4 -p factory-cli --test project_cmd`
Expected: the 4 new tests FAIL because the block is missing.

- [ ] **Step 4: Implement `fn builder_command_lines(cfg: &Config) -> Vec<String>`** in `project.rs` and add its lines inside the non-degraded branch of `show`, after the settings lines.

The first line is `builder commands:`. Codex is checked first and gives `not used by codex`. Then `builder_permissions = false` gives `not set by the factory (builder_permissions = false)`. Otherwise one `- <rule>` line for each tool that `builder_allowed_tools(&Config::default())` does not hold, then `plus the base read commands`.

- [ ] **Step 5: Update the docs and the pinned phrases**

- Software factory doc, "Builder permissions": replace the "Derived programs" line with the seven rule steps, a short example table from the spec, that `uv` has no special case, that setup commands grant nothing, and that it is not a sandbox. Keep the phrases `cd web && bun test` and `duplicates are removed`. Add no probe results, because the owner runs the real-claude probe after the merge.
- `project-toml-reference.md`: describe derived rules as `Bash(<prefix>:*)`, list each preset's `builder_allow`, and say a project value replaces the preset list.
- User guide: show the `builder commands:` block under `factory project show`, say what to do when a command is refused (add a `builder_allow` entry), and that upgrading changes what builders may run, so run `factory presets refresh` and check `factory project show`.
- `agent_lint.rs`: change the required phrase `Bash(<program>:*)` to `Bash(<prefix>:*)`.

- [ ] **Step 6: Run the tests**

Run: `cargo test -j4 -p factory-cli`
Expected: all pass, including the 4 new tests and `agent_lint`.

- [ ] **Step 7: Format and lint** `factory-cli`.

Next plan: none
