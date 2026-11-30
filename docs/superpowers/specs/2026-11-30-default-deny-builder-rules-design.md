# Default-deny derived builder rules

## Goal

A builder may extend only approved command prefixes, and runs every other check command exactly as written.

## Overview

The driver turns the first word of every `[[checks]]` command and `check_hints` entry into
`Bash(<program>:*)`. A check such as `poetry run pytest` therefore grants `Bash(poetry:*)`, and
the builder can run `poetry run git commit`, which passes the ban on `git` and `rm`. The same holds
for `npx`, `bunx`, `pdm`, `hatch`, `pipx`, `python`, `node` and `make`. The only filter is a list of
banned programs. Ticket #153 asks for a default-deny rule.

This is not a sandbox. Tests, `make` targets and `package.json` scripts run code the builder writes.
The change stops a builder from starting a banned program directly.

## Current state

| Piece | Today |
|---|---|
| Derivation | `derived_programs` and `program_of` keep one word per command (`crates/factory-engine/src/permissions.rs:114-140`) |
| Special case | `NEVER_DERIVED_PROGRAMS` skips `uv` and `uvx` (`permissions.rs:20`) |
| Ban list | `NEVER_ALLOWED_PROGRAMS` and `builder_program_ok` (`crates/factory-core/src/config.rs:728`, `:793`) |
| Extra rules | `builder_allow`, validated by `check_builder_allow` (`config.rs:738`). Only the `python` preset sets it |
| Guard test | `allowlist_never_contains_commit_add_push_rm_curl` matches substrings such as `rm` (`permissions.rs:333`) |
| `project show` | Lists settings, not the allowed commands (`crates/factory-cli/src/project.rs:239`) |
| Docs | "Derived programs" in `docs/reference/software-factory.md:470` |

Gaps: launchers pass the ban, the `uv` special case covers one launcher only, and a user cannot see
the rules a builder gets.

Past builder runs on this repo used mostly `cargo test`, `cargo fmt`, `cargo clippy` and
`cargo check`, and a few times `cargo run`, `cargo info`, `cargo search` and `cargo clean`.

## Non-goals

- A sandbox for builder runs.
- Any change to the base list, the deny rules, the file guard, reviewer or KB runs, or Codex runs.
- A per-project switch back to whole-program rules.
- Changing check commands or how checks run.

## Design

```
check command or hint -> drop NAME=value
  -> starts with an approved prefix?  yes: Bash(<prefix>:*)
  -> no: safe to name exactly?        yes: Bash(<command>)   no: nothing
```

### 1. The rule

For each command of every `[[checks]]` rule (`commands`, `format`, `lint`), then each
`check_hints` entry:

1. Split on whitespace and drop the leading `NAME=value` words. Nothing left derives nothing.
2. When the first words equal an approved prefix, compared word by word, the rule is
   `Bash(<prefix>:*)`. Any words may follow in the check command, placeholders included.
3. Otherwise the rule is the exact command, `Bash(<words joined by one space>)`, with no `:*`.
   The builder may run that command and nothing appended to it.
4. No exact rule is derived when a word holds `{` or `<`, when the first word fails
   `builder_program_ok` or is a base program (`cd ls cat head tail wc grep find pwd`), or when any
   word holds a character outside ASCII letters, digits and `_ - . / = @ : + %`.
5. Duplicates are removed, first use wins.

The approved prefixes are a fixed constant in the driver. A project cannot extend it, and uses
`builder_allow` for anything else.

| Tool | Approved prefixes |
|---|---|
| cargo | `cargo check`, `cargo test`, `cargo fmt`, `cargo clippy` |
| go | `go test`, `go vet`, `go build` |
| dotnet | `dotnet build`, `dotnet test`, `dotnet format` |
| bun | `bun test`, `bun run typecheck`, `bun run lint` |
| bundle | `bundle exec rspec`, `bundle exec rubocop` |
| uv | `uv run --locked pytest`, `uv run --locked ruff format`, `uv run --locked ruff check` |

| Command | Rule |
|---|---|
| `cargo test -j4 -p {crate}` | `Bash(cargo test:*)` |
| `cargo clippy -j4 --all-targets -- -D warnings` | `Bash(cargo clippy:*)` |
| `uv run --locked ruff format --check` | `Bash(uv run --locked ruff format:*)` |
| `cargo run -p x` | `Bash(cargo run -p x)` |
| `node --test` | `Bash(node --test)` |
| `gofmt -d .` | `Bash(gofmt -d .)` |
| `pdm run -v` | `Bash(pdm run -v)` |
| `uv` | `Bash(uv)` |
| `poetry run git status` | `Bash(poetry run git status)` |
| `cargo +nightly test` | `Bash(cargo +nightly test)` |
| `make {target}` | nothing |
| `cd web && bun test` | nothing |
| `timeout 600 cargo test` | nothing |
| `tool run a,b` | nothing |

Signature: `fn rule_of(command: &str) -> Option<String>` returns the whole `Bash(...)` rule and
replaces `program_of`. `derived_rules(config) -> Vec<String>` replaces `derived_programs`.
`builder_allowed_tools` keeps its signature and order: base list, derived rules, `builder_allow`.

`NEVER_DERIVED_PROGRAMS` is removed. `uv` has no special case, because a one-word command now
gives an exact rule.

### Effect on existing checks

Commands outside the approved list can no longer take extra arguments. For example, `node --test`
or `bun run test` allow only that exact line. A project that needs arguments adds a `builder_allow`
entry such as `Bash(node --test:*)`.

### 2. Preset `builder_allow`

Each preset allows what its builder rules name, plus install and add-dependency commands. No preset
allows a `run` command such as `cargo run` or `go run`.

| Preset | `builder_allow` entries (each as `Bash(<entry>:*)`) |
|---|---|
| rust | `cargo add` |
| go | `go get`, `go mod tidy`, `go mod download`, `gofmt` |
| ruby | `bundle exec rake test`, `bundle install`, `bundle add` |
| csharp | `dotnet restore`, `dotnet add` |
| node | `bun install`, `bun add`, `bun run test`, `bun run format:check` |
| python | unchanged: `uv run --locked pytest`, `uv run --locked ruff`, `uv add`, `uv sync` |

`gofmt` is allowed whole because it only formats files, and its exact check rule cannot fix a
format failure.

A project's `builder_allow` replaces the preset's list, as every project list does. Unedited preset
files get the new entries through `factory presets refresh`.

### 3. `factory project show`

After the settings, print a `builder commands:` block.

- One `- <rule>` line for each entry of `builder_allowed_tools` that is not in the list for a
  default config, so only derived and `builder_allow` rules show.
- Then the line `plus the base read commands`.
- With `builder_permissions = false`: the single line `not set by the factory (builder_permissions = false)`.
- For a Codex project: the single line `not used by codex`.
- A degraded project prints no block, as it prints no settings.

### 4. Docs

Rewrite the "Derived programs" line of the software factory doc with the rule, a short table and the
not-a-sandbox note. Update `project-toml-reference.md` (`builder_allow`, the preset entries) and the
user guide (`project show` output, what to do when a command is refused). Say that upgrading changes
what builders may run, and to check `factory project show` and run `factory presets refresh`.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| A builder runs a command outside the rules | Claude refuses it, as for any refused command today |
| A check that derives nothing (step 4) | No rule and no error. The check still runs. `builder_allow` can add one |
| A word with a comma, quote or `*` in a command with no approved prefix | Nothing is derived, since `--allowedTools` joins rules with commas |
| Such a word after an approved prefix | The prefix rule holds only approved words, so it is derived |
| A fail-closed config | Base list only, as today |
| An edited preset file that lacks the new entries | The project gets derived rules only until refresh with `--force` or a manual edit |

## Testing

In `factory-engine`, tests module of `permissions.rs`:

- `rules_follow_the_table`: every row of the rule table above.
- `every_approved_prefix_derives_an_open_rule`: each approved prefix followed by `x` gives
  `Bash(<prefix>:*)`.
- `a_lookalike_word_gets_no_open_rule`: `cargo testx`, `go tests`, `bun run lint:fix` give exact
  rules.
- `every_preset_derives_its_exact_rules`: for each preset, the sorted list of non-base rules,
  derived and `builder_allow`, equals a literal list.
- `real_project_check_shapes_derive_exact_rules`: literal commands `bun run --cwd web typecheck`,
  `bun install --cwd web --frozen-lockfile`, `go test ./...`, `bun run tsc --noEmit`,
  `bun run test --run --maxWorkers=50%`, `node --test`, with the expected rules.
- `no_rule_allows_a_banned_word`: for every preset, no rule holds the word `commit`, `push`,
  `reset`, `rm`, `curl`, `sudo`, `sh` or `bash`, or the pair `git add`. It compares whole words,
  and replaces the substring test, because `format` holds `rm`.
- Update every existing test that expects a whole-program rule. Setup commands still grant nothing.

In `factory-cli`: `project_show_lists_the_builder_commands`, plus one test each for permissions off
and for a Codex project.

Manual probe, recorded in the probe table of the software factory doc: with the real `claude`, allow
`Bash(cargo test:*)`, `Bash(uv run --locked pytest:*)` and `Bash(node --test)`. The two open rules
run with extra arguments, and `node --test` runs alone. `node --test x`, `cargo run`,
`uv run git status` and `cargo test && cargo run` are refused. The owner runs it after the merge.

Commands: `cargo test -j4 -p factory-engine`, `cargo test -j4 -p factory-core`,
`cargo test -j4 -p factory-cli`.

## Files changed

| File | Change |
|---|---|
| `crates/factory-engine/src/permissions.rs` | the rule, the approved prefixes, tests |
| `crates/factory-core/presets/{rust,go,ruby,csharp,node}/config.toml` | `builder_allow` |
| `crates/factory-core/src/preset.rs` | preset tests |
| `crates/factory-cli/src/project.rs` and its tests | `builder commands:` block |
| `docs/reference/software-factory.md`, `project-toml-reference.md`, `docs/guides/factory-user-guide.md` | docs |

## Constraints

- A missing or broken config stays fail-closed.
- Config text reaches `--allowedTools` only after the word and character checks.
- `factory-core` keeps no I/O dependencies. No new crate dependency.
- cargo commands are per crate with `-j4`. No unwrap in production code.

## Acceptance criteria

- Every row of the rule table derives exactly the shown rule.
- Only the approved prefixes give a rule ending in `:*` from a check command or hint.
- Every other derived rule allows exactly the command as written.
- A command with a disallowed character and no approved prefix derives nothing.
- `uv` has no special case, and setup commands grant nothing.
- Each preset yields exactly its listed rules and none allows a `run` command beyond its checks.
- No preset rule holds a banned word, compared as a whole word.
- `factory project show` lists the derived and extra rules, and says when permissions are off or unused.
- The docs describe the rule, the upgrade effect and that it is not a sandbox.

## Out of scope

- Any sandbox or command rewriting.
- A project setting that extends the approved prefixes.

## Decisions

- How are rules derived? Options: command prefix, safe program list, full command only, leave as is. Chosen: command prefix, later narrowed by the next decision. Decided by: user
- Which commands may take extra arguments, since trimming leaked and `uv` or `make` alone allowed everything? Options: approved list else exact, trim with patches, accept as is. Chosen: only approved prefixes are open, every other command is exact, with no `uv` special case. Decided by: user
- Is `gofmt` allowed whole, `gofmt -w` included? Options: allow, do not allow. Chosen: allow. Decided by: user
- What do presets allow beyond checks? Options: named plus dependency commands, named only, also run. Chosen: named plus dependency commands. Decided by: user
- How does it roll out? Options: no switch and show rules, opt-out setting, docs only. Chosen: no switch, `project show` prints the rules, `builder_permissions = false` stays. Decided by: user
- How is it proven? Options: tables and one probe, unit tests only, live smoke test. Chosen: tables and one manual probe. Decided by: user
