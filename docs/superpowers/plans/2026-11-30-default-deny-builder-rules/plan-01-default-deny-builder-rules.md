# Default-Deny Builder Rules Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **Spec:** docs/superpowers/specs/2026-11-30-default-deny-builder-rules-design.md

> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** Derive builder allow rules from approved prefixes or exact commands instead of whole programs, give presets the extra rules they need and show the result in `factory project show`.

**Commit:** feat(permissions): derive default-deny rules

**Architecture:** A pure function in `factory-engine/src/permissions.rs` turns one check command into an approved prefix rule, an exact rule or nothing; `builder_allowed_tools` keeps its signature and order. The presets gain `builder_allow` lists, and `factory project show` prints the rules by calling `builder_allowed_tools`. The logic is pure string work, so it needs no port.

**Tech Stack:** Rust, TOML presets, Markdown docs.

## Global Constraints

- A missing or broken config stays fail-closed: the base list only.
- Only the approved prefixes give a derived rule ending in `:*`. Config text reaches `--allowedTools` only as an exact rule whose characters are ASCII letters, digits and `_ - . / = @ : + %`.
- The base list, the deny rules, the file guard, reviewer, KB and Codex runs do not change.
- No preset allows a `run` command such as `cargo run` or `go run` beyond what its checks name.
- No new crate dependency. `factory-core` keeps no I/O dependencies.
- cargo commands are per crate with `-j4`, never `--workspace` or `--all`, never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")`. No `#[allow(...)]`.
- Comments are short full sentences that end with a period.

## Review Focus

1. A command that only looks like an approved prefix, such as `cargo testx` or `bun run lint:fix`: the user expects an exact rule. Pinned by `a_lookalike_word_gets_no_open_rule`.
2. A command with extra spaces, such as `  cargo   test  `: the user expects `Bash(cargo test:*)`. Pinned by `extra_whitespace_collapses`.
3. An odd character after an approved prefix, such as `go test -coverpkg=a,b ./...`: the user expects the open rule with no comma in it. Pinned by `an_odd_word_after_an_approved_prefix_is_left_out`.
4. A script path with arguments, such as `./scripts/test.sh x`: the user expects exactly that command. Pinned by `script_path_program_keeps_its_path`.
5. A project that sets its own `builder_allow`: the user expects `project show` to list that list and none of the preset extras. Pinned by `project_show_lists_a_project_builder_allow_in_place_of_the_preset`.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-engine/src/permissions.rs` | the rule, the approved prefixes, tests |
| `crates/factory-core/presets/{rust,go,ruby,csharp,node}/config.toml` | preset `builder_allow` |
| `crates/factory-cli/src/project.rs`, `tests/project_cmd.rs` | the `builder commands:` block |
| `docs/reference/software-factory.md`, `project-toml-reference.md`, `docs/guides/factory-user-guide.md` | docs |
| `crates/factory-cli/tests/agent_lint.rs` | pinned doc phrases |

### Task 1: The default-deny rule

**Files:**
- Modify: `crates/factory-engine/src/permissions.rs`
- Test: its tests module

**Interfaces:**
- Consumes: `factory_core::{builder_program_ok, is_env_assignment}`, `BASE_PROGRAMS`.
- Produces: `const APPROVED_PREFIXES: [&str; 18]`; `fn rule_of(command: &str) -> Option<String>`, the whole `Bash(...)` rule; `fn derived_rules(config: &Config) -> Vec<String>`, in order of first use without duplicates. They replace `program_of` and `derived_programs`. `NEVER_DERIVED_PROGRAMS` is removed. `builder_allowed_tools` keeps its signature.

- [ ] **Step 1: Read** the spec sections "The rule" and "Testing", and the whole of `permissions.rs`.

- [ ] **Step 2: Write the failing tests**

```rust
#[test]
fn rules_follow_the_table() {
    let table: [(&str, Option<&str>); 17] = [
        ("cargo test -j4 -p {crate}", Some("Bash(cargo test:*)")),
        ("cargo clippy -j4 --all-targets -- -D warnings", Some("Bash(cargo clippy:*)")),
        (
            "uv run --locked ruff format --check",
            Some("Bash(uv run --locked ruff format:*)"),
        ),
        ("cargo run -p x", Some("Bash(cargo run -p x)")),
        ("node --test", Some("Bash(node --test)")),
        ("gofmt -d .", Some("Bash(gofmt -d .)")),
        ("pdm run -v", Some("Bash(pdm run -v)")),
        ("uv", Some("Bash(uv)")),
        ("poetry run git status", Some("Bash(poetry run git status)")),
        ("cargo +nightly test", Some("Bash(cargo +nightly test)")),
        ("FOO=1 BAR=2 cargo test", Some("Bash(cargo test:*)")),
        ("make {target}", None),
        ("cd web && bun test", None),
        ("timeout 600 cargo test", None),
        ("tool run a,b", None),
        ("prettier --check **/*.ts", None),
        ("grep -r x", None),
    ];
    for (command, want) in table {
        assert_eq!(rule_of(command).as_deref(), want, "{command}");
    }
}

#[test]
fn every_approved_prefix_derives_an_open_rule() {
    for prefix in APPROVED_PREFIXES {
        assert_eq!(
            rule_of(&format!("{prefix} x")),
            Some(format!("Bash({prefix}:*)")),
            "{prefix}"
        );
    }
}

#[test]
fn a_lookalike_word_gets_no_open_rule() {
    for command in ["cargo testx", "go tests", "bun run lint:fix"] {
        assert_eq!(rule_of(command), Some(format!("Bash({command})")), "{command}");
    }
}

#[test]
fn extra_whitespace_collapses() {
    assert_eq!(rule_of("  cargo   test  ").as_deref(), Some("Bash(cargo test:*)"));
}

#[test]
fn an_odd_word_after_an_approved_prefix_is_left_out() {
    assert_eq!(
        rule_of("go test -coverpkg=a,b ./...").as_deref(),
        Some("Bash(go test:*)")
    );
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
| `prose_check_hint_adds_only_a_harmless_rule` | base plus `Bash(run the tests)` |
| `script_path_program_keeps_its_path` | base plus `Bash(./scripts/test.sh x)` |
| `a_lint_only_program_is_allowed_for_the_builder` | holds `Bash(golangci-lint run)` |
| `duplicates_collapse_to_first_position` | base plus `Bash(cargo a)`, `Bash(make b)`, `Bash(cargo c)`, `Bash(make d)` |
| `builder_allow_comes_last` | base plus `Bash(cargo t)`, `Bash(make:*)` |
| `the_python_preset_grants_only_narrow_uv_rules` | the `uv` rules in order, each ending `:*`: `uv run --locked pytest`, `uv run --locked ruff format`, `uv run --locked ruff check`, `uv run --locked ruff`, `uv add`, `uv sync` |

Replace `uv_is_never_derived_and_setup_grants_nothing` with `setup_commands_grant_nothing`: with `setup = ["poetry install"]` and no checks, `builder_allowed_tools` equals `base()`.

- [ ] **Step 3: Run them to see the failure**

Run: `cargo test -j4 -p factory-engine permissions`
Expected: compile errors `cannot find function 'rule_of'` and `cannot find value 'APPROVED_PREFIXES'`.

- [ ] **Step 4: Implement `APPROVED_PREFIXES`, `rule_of` and `derived_rules`**

The 18 prefixes: `cargo check`, `cargo test`, `cargo fmt`, `cargo clippy`, `go test`, `go vet`, `go build`, `dotnet build`, `dotnet test`, `dotnet format`, `bun test`, `bun run typecheck`, `bun run lint`, `bundle exec rspec`, `bundle exec rubocop`, `uv run --locked pytest`, `uv run --locked ruff format`, `uv run --locked ruff check`.

The order in `rule_of` is fixed:

1. Split on whitespace and skip the leading `NAME=value` words. Nothing left gives `None`.
2. When the leading words equal a prefix, compared word by word, give `Bash(<prefix>:*)`.
3. Give `None` when a word holds `{` or `<`, the first word fails `builder_program_ok` or is in `BASE_PROGRAMS`, or any word holds a disallowed character.
4. Else give `Bash(<words joined by one space>)`.

`derived_rules` reads the same commands as today: every rule's `all_commands()`, then `check_hints`. The test-only import of `NEVER_ALLOWED_PROGRAMS` stays as it is.

- [ ] **Step 5: Run the tests**

Run: `cargo test -j4 -p factory-engine`
Expected: all pass, including the new tests.

- [ ] **Step 6: Format and lint** `factory-engine` with `cargo fmt -p factory-engine -- --check` and `cargo clippy -j4 -p factory-engine --all-targets -- -D warnings`.

### Task 2: Preset `builder_allow`

**Files:**
- Modify: `crates/factory-core/presets/rust/config.toml`, `go/config.toml`, `ruby/config.toml`, `csharp/config.toml`, `node/config.toml`
- Test: the tests module of `crates/factory-engine/src/permissions.rs`

**Interfaces:**
- Consumes: `builder_allowed_tools` and `rule_of`, which returns the whole `Bash(...)` rule.
- Produces: the preset rule lists below. The `python` preset does not change.

- [ ] **Step 1: Read** the spec section "Preset `builder_allow`" and the six preset `config.toml` files.

- [ ] **Step 2: Write the failing test**

```rust
#[test]
fn every_preset_derives_its_exact_rules() {
    // A rule listed here without `:*` is added as an exact rule.
    let table: [(&str, &[&str], &[&str]); 6] = [
        (
            "rust",
            &["cargo check", "cargo test", "cargo fmt", "cargo clippy", "cargo add"],
            &[],
        ),
        (
            "go",
            &[
                "go test", "go vet", "go build", "go get", "go mod tidy", "go mod download",
                "gofmt",
            ],
            &["gofmt -d ."],
        ),
        (
            "ruby",
            &[
                "bundle exec rspec",
                "bundle exec rubocop",
                "bundle exec rake test",
                "bundle install",
                "bundle add",
            ],
            &[],
        ),
        (
            "csharp",
            &["dotnet build", "dotnet test", "dotnet format", "dotnet restore", "dotnet add"],
            &[],
        ),
        (
            "node",
            &[
                "bun run typecheck", "bun test", "bun run lint", "bun install", "bun add",
                "bun run test", "bun run format:check",
            ],
            &[],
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
            &[],
        ),
    ];
    assert_eq!(table.len(), factory_core::preset::PRESET_NAMES.len());
    for (name, open, exact) in table {
        let p = factory_core::preset::embedded(name).expect("preset");
        let cfg = Config::parse(p.config).expect("preset parses");
        let mut got: Vec<String> = builder_allowed_tools(&cfg)
            .into_iter()
            .filter(|t| !base().contains(t))
            .collect();
        let mut want: Vec<String> = open.iter().map(|r| format!("Bash({r}:*)")).collect();
        want.extend(exact.iter().map(|r| format!("Bash({r})")));
        got.sort();
        want.sort();
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn real_project_check_shapes_derive_exact_rules() {
    let table = [
        ("bun run --cwd web typecheck", "Bash(bun run --cwd web typecheck)"),
        (
            "bun install --cwd web --frozen-lockfile",
            "Bash(bun install --cwd web --frozen-lockfile)",
        ),
        ("go test ./...", "Bash(go test:*)"),
        ("bun run tsc --noEmit", "Bash(bun run tsc --noEmit)"),
        (
            "bun run test --run --maxWorkers=50%",
            "Bash(bun run test --run --maxWorkers=50%)",
        ),
        ("node --test", "Bash(node --test)"),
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

- Software factory doc, "Builder permissions": replace the "Derived programs" line with the five rule steps, the approved prefix table and a short example table from the spec, the effect on existing checks, that `uv` has no special case, that setup commands grant nothing, and that it is not a sandbox. Keep the phrases `cd web && bun test` and `duplicates are removed`. Add no probe results, because the owner runs the real-claude probe after the merge.
- `project-toml-reference.md`: describe derived rules as `Bash(<prefix>:*)` for approved prefixes and exact `Bash(<command>)` otherwise, list each preset's `builder_allow`, and say a project value replaces the preset list.
- User guide: show the `builder commands:` block under `factory project show`, say what to do when a command is refused (add a `builder_allow` entry), and that upgrading changes what builders may run, so run `factory presets refresh` and check `factory project show`.
- `agent_lint.rs`: change the required phrase `Bash(<program>:*)` to `Bash(<prefix>:*)`.

- [ ] **Step 6: Run the tests**

Run: `cargo test -j4 -p factory-cli`
Expected: all pass, including the 4 new tests and `agent_lint`.

- [ ] **Step 7: Format and lint** `factory-cli`.

Next plan: none
