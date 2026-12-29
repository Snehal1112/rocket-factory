# project.toml reference

Everything you can set in a registered project's `project.toml`, with defaults, validation, where each key takes effect and examples. Verified against the code on 2026-11-22 (commit `5452e2b`). Source files are named so you can re-check. For the pipeline itself, read `software-factory.md`.

## Where the file lives

`<factory home>/projects/<name>/project.toml`. The factory home is `$FACTORY_HOME`, else `~/.factory`. Create it with `factory project add <path> --preset <name>`, then edit it by hand.

A project is a registration, not a copy. The repo stays where it is. The state folder (board, events, jobs) and the worktrees sit next to `project.toml` in the project folder.

## File structure

```toml
repo   = "/abs/path/to/checkout"   # required, absolute
preset = "rust"                    # required, "rust", "go", "ruby", "csharp", "node" or "python"

subpath = "apps/web"               # optional, only for a project in a subfolder of the repo

[settings]                         # optional, every key below is optional
base_branch = "main"
```

Rules:

- `subpath` is the project folder relative to the git top folder `repo`, with `/` separators. Absent means the project is the repo top folder. `factory project add <repo>/apps/web` writes it. It must be a relative path without `..` and must name an existing folder, otherwise the project shows as disabled. A job may change only files inside this folder, the agents start there, and every path in `risk_paths` and `[[checks]]` (`paths`, and the working directory of the commands) is relative to it, not to the repo root. A project without `subpath` is unchanged.
- Only `repo`, `preset`, `subpath` and `[settings]` are allowed at the top level. Any other key makes the file unreadable (`#[serde(deny_unknown_fields)]` on `ProjectFile` in `factory-core/src/project.rs`).
- `[settings]` takes any `Config` key from the next sections. An unknown key or a wrong type makes the project fail closed (see "Fail closed").
- `factory project add` writes `repo`, `preset`, `subpath` (for a subfolder), `base_branch` and `cache_ttl` as real settings. Below them it writes every other setting as a commented line with the value the project gets while the line stays commented: the built-in default, or the preset's value marked `# From the <preset> preset.` A setting that is unset by default shows an example value and what unset means. Remove the `# ` to set one.
- `factory project defaults <name>` (or `--all`) adds the same commented lines to an older file. It skips every setting the file already sets or already has as a commented line, keeps the rest of the text as it is, puts the lines inside `[settings]` before any `[[settings.checks]]` table, and does nothing when every setting is listed. The lines live in `factory-core/src/settings_block.rs`, and a test fails when a `Config` key is missing there or a shown value differs from the real default.
- `factory project show <name>` lists every setting under `settings:` with the value the project runs with and its source: `(default)`, `(preset)` or `(project)`. A long list shows its size, such as `9 entries`. A failed-closed project shows no list.

## How settings combine

Resolution order, last one wins (`factory-core/src/resolve.rs`):

1. Built-in defaults for every missing key.
2. The preset, `<home>/presets/<preset>/config.toml`.
3. `[settings]` in `project.toml`. A value here replaces the preset's value for that key, lists included. Nothing in `[settings]` is additive.
4. The repo file `.factory/override.toml`, read from the tip of the base branch. It can only add to `risk_paths` and `checks`.
5. `.factory/**` is always added to `risk_paths`.

The repo's `.claude/factory/config.toml` is not a layer for a registered project. It is only used by the old in-repo layout.

Because lists are replaced, copy the preset's entries into your list when you want to keep them. Put them first, then your own.

## Settings reference

Defaults come from `Config::default()` in `factory-core/src/config.rs`. A value of `0` where "above 0" is required makes the config invalid.

### Limits and rounds

| Key | Type | Default | Effect |
|---|---|---|---|
| `budget_weighted` | integer | 1000000 | Cap on weighted tokens for the whole job, summed over all runs. The runner kills the agent when the job reaches it and warns at 80%. Above 0. |
| `diff_cap_lines` | integer | 4000 | Cap on changed lines of the whole job diff. A bigger diff parks as `diff-too-large`. Above 0. |
| `fix_rounds` | integer | 2 | Fix rounds allowed after a failure. When used up, failing checks park as `checks-failed` and review changes park as `changes-remain`. `0` parks on the first failure. |
| `risky_fix_rounds` | integer | unset (same as `fix_rounds`) | Fix rounds a risky diff may use, for failing checks and for review findings, before it parks. 0 parks a risky diff at its first failing check or CHANGES verdict. |
| `dependents_cap` | integer | 6 | Most direct dependents a `{dependents}` check command expands to. The rest are skipped, and `checks.md` names them. |
| `unchecked_paths` | list of globs | `[]` | Paths that no check covers on purpose. They are never reported as uncovered. Doc paths are never reported either. Matching ignores case. The rust preset sets `LICENSE`, `LICENSE-*`, `LICENSE.txt`, `COPYING`, `COPYING.*`, `.gitignore`, `.gitattributes` and `.editorconfig`, which match at the repo root only. |
| `stall_minutes` | integer | 10 | Minutes without any stream event before the driver kills the agent. Applies to builder, reviewer, spec reviewer and KB agents. The check is approximate. |
| `min_free_disk_mb` | integer | 2048 | Free space, in MB, that the job worktree's filesystem and the factory home's must each have before a builder starts. While either is short, the job waits up to 25 minutes, then parks `machine-waiting`. `0` turns the check off. |

Weighted tokens are `input + cache_creation + output + cache_read / 10` (`factory-core/src/budget.rs`). When a builder is killed on budget it parks as `builder-stopped`. `budget-stopped` is only used when a reviewed round finds the budget gone.

### Models

| Key | Type | Default | Effect |
|---|---|---|---|
| `agent_cli` | `"claude"` or `"codex"` | unset, which means `"claude"` | The CLI that runs every agent of the project. `"codex"` runs them through `codex exec --json`, with the limits in "Using Codex" in `docs/reference/software-factory.md`. Any other value makes the config invalid. `factory project add <path> --agent-cli codex` writes it with `gpt-5.6-luna` for the four model keys (`builder_model`, `reviewer_model`, `reviewer_model_large`, `kb_model`) and no `cache_ttl`. It does not seed `escalation_model`, so a Codex project without it does not escalate. |
| `allow_api_key` | bool | unset, which follows `FACTORY_ALLOW_API_KEY` | Whether this project's Claude agents may bill the API key in the environment. `true` passes `ANTHROPIC_API_KEY` through and fails the run when none is set. `false` always removes the key, even when `FACTORY_ALLOW_API_KEY=1`. Needs `agent_cli = "claude"`. |
| `api_key_file` | path | unset | A file that holds the Anthropic API key for this project only, so projects can use different keys. Absolute or starting with `~/`. The driver reads it at the start of every agent run and sets `ANTHROPIC_API_KEY` for that run. It implies `allow_api_key = true` and conflicts with `allow_api_key = false` and with `agent_cli = "codex"`. The file holds one line, and group and others must not be able to read it (`chmod 600`). A missing, empty, multi-line or readable-by-others file fails the run; it never falls back to the login. The key is never stored in `project.toml`, the log, the events or the ledger. The file holds only the key, on one line, with mode 600; a shell file with `export ANTHROPIC_API_KEY=...` is refused. `factory project show` reads it the same way and lists a file the agents could not use under `problems`. |
| `builder_model` | string | `"claude-sonnet-5-5"` | `--model` for every builder run. Not blank. |
| `reviewer_model` | string | `"claude-sonnet-5-5"` | Reviewer model. Not blank. |
| `reviewer_model_large` | string | `"claude-opus-5-5"` | A stronger reviewer. Used when the diff is risky, or the round's changed lines are strictly above `reviewer_large_over_lines`. To turn the switch off, set it to the same name as `reviewer_model`. Not blank. `factory project add --agent-cli codex` seeds it with the Codex model. A Codex project whose files do not set it gets no large reviewer, since `"opus"` is a Claude model. |
| `reviewer_large_over_lines` | integer | 800 | The threshold above. It counts the round diff, not the whole job diff. Above 0. |
| `security_large_on_size` | boolean | `false` | When false, a diff that is large but not risky runs the security review on `reviewer_model`. When true, the security reviewer gets the same model as the code reviewer. A risky diff and a job's `--model` are not affected. |
| `escalation_model` | string | `"claude-opus-5-5"` | The builder model for a fix round once `escalate_after_fix_rounds` fix rounds were spent without fixing the job. The escalated round starts a fresh session. A job's own `--model` wins. A Codex project without the key does not escalate. To turn escalation off, set `escalate_after_fix_rounds` at or above `fix_rounds`; the key cannot be unset in TOML. Not blank. |
| `escalate_after_fix_rounds` | integer | 1 | Fix rounds spent before the next one escalates. `0` escalates the first fix round. At or above `fix_rounds` it never escalates. |
| `kb_model` | string | `"claude-sonnet-5-5"` | KB refresher. Not blank. |

The defaults are full model IDs, not the `sonnet` and `opus` aliases, so a new model release does not change what the factory runs. A model name that contains `fable` (any case) in any of the five model keys (the four above and `escalation_model`) makes the config invalid, so the project fails closed. Every Claude run also sets `CLAUDE_CODE_SUBAGENT_MODEL` to its own model, so the helper agents a builder or a skill starts run on the same model.

The choice of reviewer model is written to the ledger as `review model: ...`. Weighted tokens ignore the model, so a stronger model's extra cost does not show in `factory tokens`.

### Ignored settings

The driver writes the commit messages, so `commit_model`, `commit_subagents`, `commit_budget_weighted`, `commit_batch` and `commit_plugins` have no effect. They still load, so an old `project.toml` stays valid, and `factory run` prints `warning: <key> has no effect, the driver writes commit messages` for each one a project file sets. Remove them when convenient.

### Builder prompt

| Key | Type | Default | Effect |
|---|---|---|---|
| `builder_excerpt` | bool | true | A task builder gets the plan header, its own task and the spec goal, design, edge cases, decisions, scope and acceptance criteria (the goal and the whole acceptance criteria always, the other sections while they fit under 8192 bytes). It falls back to the whole plan, with a notice event, when the plan has no `### Task N:` section for that task. |
| `builder_simplify` | bool | true | Each new-task builder runs the built-in `simplify` skill on its changes after its checks pass, inline and limited to the task's files. Claude runs only; fix rounds and crash resumes never get it. `false` drops the line. |
| `builder_carry_session` | bool | true | Resume the previous task's builder session for the next task of a plan while the prompt cache is alive. |
| `builder_carry_max_ctx` | integer | 45000 | The largest end-of-task context that may be carried. Must be above 0. |
| `fix_fresh_over_ctx` | integer | 60000 | A fix round or rework that would resume the last builder session starts a fresh fix builder instead when that builder ended longer ago than the cache idle limit (240s, or 3300s with `cache_ttl = "1h"`) and its end context is above this. The fresh builder reads the job diff and the findings, so it does not pay to rebuild an expired cache of a large session. The ledger shows `fresh fix builder (idle {secs}s over {limit}s, context {ctx} over {max})`. `0` means always fresh once idle. Claude only: Codex fix rounds always resume. |
| `read_first` | string list | `[]` | Files or folders the builder is told to read first. They are plain text in the prompt, relative to the job worktree, and the driver does not check them. Used in the first builder prompt, the per-task builder prompt and the fresh fix builder prompt, not in resume prompts and not for the reviewer. |
| `builder_rules` | string list | `[]` | Joined into one `Rules:` line in the first builder prompt, the per-task builder prompt and the fresh fix builder prompt. Not in the resume prompt. |
| `check_hints` | string list | `[]` | Example check commands, shown only in the resumed fix-builder prompt, as `Run the relevant checks (for example ...)`. They do not run anything. |
| `builder_permissions` | bool | true | Each builder run gets permission mode `acceptEdits`, an allowlist of tools and the job folder as an extra directory, so it never waits on a prompt. `false` restores the old builder arguments. |
| `builder_allow` | string list | `[]` | Extra allow rules such as `Bash(make:*)`, added after the derived ones. A value in `project.toml` replaces the preset's list. Rules for the programs in `git`, `rm`, `rmdir`, `curl`, `sudo`, `sh`, `bash`, `env` and `xargs` are refused, as are shell operators; with a bad entry the whole config fails closed. |
| `reviewer_rules` | string list | `[]` | Joined into one line in the reviewer prompt, before the review checks. The prompt only, nothing enforces them. |
| `reviewers` | string list | `["code"]` | The review roles a new job gets. Allowed values are `code` and `security`. It must include `code` and hold no duplicate; anything else is a config error. |
| `security_rules` | string list | `[]` | Joined into one line in the security reviewer prompt. The prompt only, nothing enforces them. |
| `plan_rules` | string list | `[]` | Rules for plans. Only the global `/factory` command reads them, through `factory project show`. The driver never puts them in a prompt, and the plan lint does not check them. |

For all five string lists, every entry must be one non-empty line, with no newline.

### Builder permissions

With `builder_permissions = true`, the builder's allowlist is built in this order:

- A fixed base: the tools `Read`, `Grep`, `Glob`, `Skill` and `Agent`, the programs `cd`, `ls`, `cat`, `head`, `tail`, `wc`, `grep`, `find` and `pwd`, and `git status`, `git diff`, `git log` and `git show`.
- One rule for each `[[checks]]` command (`commands`, `format` and `lint`) and each `check_hints` entry, after leading `NAME=value` words. A command that starts with an approved prefix gives `Bash(<prefix>:*)`, so `cargo test -j4 -p {crate}` gives `Bash(cargo test:*)`. Any other command gives the exact rule `Bash(<command>)`, so `cargo run -p x` allows only that line. No exact rule is derived for a command that holds `{`, `<` or any other character outside ASCII letters, digits and `_ - . / = @ : + %`, or that starts with a base program or a program on the never list below. `setup` commands grant nothing.
- The `builder_allow` entries, last.

The approved prefixes are fixed: `cargo check`, `cargo test`, `cargo fmt`, `cargo clippy`, `go test`, `go vet`, `go build`, `dotnet build`, `dotnet test`, `dotnet format`, `bun test`, `bun run typecheck`, `bun run lint`, `bundle exec rspec`, `bundle exec rubocop`, `uv run --locked pytest`, `uv run --locked ruff format` and `uv run --locked ruff check`. `builder_allow` covers anything else.

Each preset sets its own `builder_allow`. Every entry below is written as `Bash(<entry>:*)`. A `builder_allow` in `project.toml` replaces the preset's list.

| Preset | `builder_allow` entries |
|---|---|
| `rust` | `cargo add` |
| `go` | `go get`, `go mod tidy`, `go mod download`, `gofmt` |
| `ruby` | `bundle exec rake test`, `bundle install`, `bundle add` |
| `csharp` | `dotnet restore`, `dotnet add` |
| `node` | `bun install`, `bun add`, `bun run test`, `bun run format:check` |
| `python` | `uv run --locked pytest`, `uv run --locked ruff`, `uv add`, `uv sync` |

Each `builder_allow` entry is `Bash(<command>:*)` or `Bash(<command>)`, where the command may hold arguments, such as `Bash(git log:*)`. It is one line, at most 200 characters, with no shell operators (`&&`, `||`, `;`, `|`, `&`, `>`, `<`, a backtick or `$(`), no quotes, no backslashes and no wildcards (`*` or `?`). `git` is accepted only before `status`, `diff`, `log`, `show` or `rev-parse`.

The never list is `git`, `rm`, `rmdir`, `curl`, `sudo`, the shells (`sh`, `bash`, `zsh`, `dash`, `ksh`, `fish`, `busybox`), `source`, `.`, `eval`, `exec`, `command` and the wrappers `env`, `xargs`, `timeout`, `nice`, `nohup`, `time`, `stdbuf` and `setsid`. None of them is derived or accepted, because a wrapper can run any other command.

The program of a `builder_allow` entry holds only letters, digits and `_ - . /`. Rules that repeat are dropped, so duplicates keep only their first position. A compound check command such as `cd web && bun test` derives nothing.

```toml
builder_allow = ["Bash(make:*)"]
```

The builder also gets deny rules for `Edit` and `Write` on the job folder, so it cannot change the plan, the spec or the ledger, and on the knowledge base folders.

### Merge and tickets

| Key | Type | Default | Effect |
|---|---|---|---|
| `base_branch` | string | `"main"` | Jobs branch from it and merge into it. Must be a valid git branch name and must not start with `factory/`. |
| `tickets_on_merge` | bool | true | After the last plan merges, file follow-up tickets first, then comment on and close the parent tickets with `gh`. `false` turns it off. A failure never changes the merge. |
| `cleanup_on_merge` | bool | true | Right after a job merges, remove its worktree and branch, as `factory cleanup <id>` does. A worktree with untracked or modified files is kept and reported. A failure never changes the merge. `false` turns it off. |
| `minor_tickets` | bool | true | After a merge, file one ticket with a checklist of the open `[minor]` findings of the last review. It needs no `tickets_on_merge`, applies to every plan of a series and never changes the merge. |
| `gate_record` | bool | false | Write gates.jsonl in each job folder, one line per gate result, for the dashboard's gate strip. |
| `intake` | bool | false | Turns on intake polling and `factory intake`. |
| `intake_source` | string | `"github"` | Where intake takes its work: `"github"` or `"notion"`. A project uses one, never both. For the setup see `../guides/notion-intake.md`. |
| `intake_label` | string | `"factory"` | The label that makes an open issue eligible. Not empty, no comma. GitHub only. |
| `priority_labels` | list of strings | `["priority: P0", "priority: P1", "priority: P2"]` | Priority labels, highest first, no duplicates. An issue without one is picked last. GitHub only. |
| `intake_poll_minutes` | integer | 15 | Minutes between polls of `factoryd`. At least 1. |
| `intake_trusted` | list of strings | `[]` | Logins whose label makes an issue eligible. Empty means the `gh` user the factory runs as. GitHub only. |
| `intake_model` | string | `"claude-opus-5-5"` | The model of the issue drafter agent. Not empty. |
| `intake_budget_weighted` | integer | 400000 | The drafter's cap on weighted tokens per issue. Above zero. |
| `notion_token_file` | string | unset | File with the Notion token: one line, mode 600, an absolute path or one that starts with `~/`. |
| `notion_data_source` | string | unset | Id of the database's data source, 32 hex characters with or without dashes. |
| `notion_app` | string | unset | The App value this project answers to. |
| `notion_trusted` | list of strings | `[]` | Notion user ids whose last edit makes a ready card eligible. |
| `notion_app_property` | string | `"App"` | Name of the select property that holds the app. |
| `notion_status_property` | string | `"Status"` | Name of the status or select property that holds the status. |
| `notion_priority_property` | string | `"Priority"` | Name of the select property that holds the priority. Empty turns priorities off. |
| `notion_priorities` | list of strings | `["P0", "P1", "P2"]` | Priority values, highest first, no duplicates. A card with another value or none is picked last. |
| `notion_status_ready` | string | `"Ready"` | A card with this status may be taken. |
| `notion_status_running` | string | `"Building"` | The status of a card the factory is working on. |
| `notion_status_done` | string | `"Done"` | The status of a merged card. |
| `notion_status_failed` | string | `"Needs attention"` | The status of a card the factory gave up on. |
| `notion_status_backlog` | string | `"Backlog"` | The status of a new leftover card. |
| `spec_review` | bool | true | `factory new` runs the read-only spec reviewer on the spec and its plans before any job exists. A `CHANGES` or missing verdict refuses the call, and `--accept-spec "<reason>"` overrides it. The reviews are saved under `<state>/spec-reviews/`. The check for risky paths without a user decision runs whatever this is. |
| `spec_review_budget_weighted` | integer | `100000` | Cap on one spec review run. A run that reaches it is refused as not finished. Above 0. |
| `log_level` | string | unset (logs at `info`) | Level of the JSON log file `log.jsonl`: `error`, `warn`, `info`, `debug` or `trace`. Any other value is a config error. The environment variable `FACTORY_LOG` (for example `debug` or `factory_engine=debug,info`) overrides it; an invalid value is ignored with a note. |
| `risk_paths` | string list | 19 built-in globs | Diffs touching these paths stop for a human after review. Replaces the preset list. See "Globs". |
| `cargo_lock_check` | bool | true | Lets a diff whose only risky paths are Cargo files (`Cargo.toml`, `Cargo.lock`) skip the risky stop when no outside code changed. A Cargo file counts only when every `risk_paths` glob that matches it names only Cargo files. All of these must hold: the lock gains and loses no outside crate; `cargo metadata --locked` passes in a clean export of the head commit; no path crate or target leaves the project and no build script changed; and the changed manifests gain no `package.build`, `package.links`, `lib.proc-macro` (or `proc_macro`), `cargo-features`, `[patch]` or `[replace]` change. Dependency tables may change freely. Anything unclear stays risky. Off means Cargo files stay risky by path. Cargo may download crates that are already in the lock. |

With `intake = true` and `intake_source = "notion"`, the token file, the data source, the app and a non-empty trusted list are required. Names must not be blank or have surrounding whitespace, and the five statuses must differ, ignoring case.

### Checks and gates

| Key | Type | Default | Effect |
|---|---|---|---|
| `setup` | string list | `[]` | Commands that prepare a job worktree, such as `uv sync --locked`. The driver runs them before the first build and before every checks run. They run like check commands: split on whitespace, no shell, in the job workdir, in their own process group, with a 900 s time limit each, in list order, stopping at the first failure. The cargo rules of "Checks" apply. A project value replaces the preset's list. The repo override file cannot set it. |
| `checks` | list of tables | `[]` | Maps changed paths to check commands. See "Checks". |
| `code_paths` | string list | `[]` | What counts as code. Empty means every path that is not a doc path. A non-empty list replaces the default. |
| `test_paths` | string list | `[]` | Paths that count as tests, when the file has at least one added line. Empty means the built-in list. Paths are relative to the project folder. A doc path counts only when `code_paths` is set and matches it. |
| `test_markers` | string list | `[]` | Substrings of an added line in a code file that mark a test. A marker that starts with a letter, a digit or `_` must not follow one of those or a dot, so `spec(` does not match `inspec(`. A marker in a comment still counts. Empty means the built-in list. |
| `require_tests` | bool | false | `true` parks a code diff that adds no test, as `no-tests`. `false` writes a ledger note and tells the reviewer to treat missing tests as a blocker. |

Built-in values when the lists are empty (`factory-core/src/gate.rs`, `risk.rs`):

- Test paths: `**/tests/**`, `**/__tests__/**`, `**/*.test.ts`, `**/*.test.tsx`, `**/*.test.js`, `**/*.test.jsx`, `**/*.test.mjs`, `**/*.spec.ts`, `**/*.spec.tsx`, `**/*.spec.js`, `**/*.spec.jsx`, `**/*.spec.mjs`, `**/*_test.rs`, `**/*_test.go`, `**/*_test.ts`, `**/tests.rs`.
- Test markers: `#[test]`, `#[tokio::test]`, `#[cfg(test)]`, `describe(`, `it(`, `test(`, `test.describe(`, `Deno.test(`, `QUnit.test(`, `func Test`. Only added lines count, as git reports them: a moved file gives only its new lines.
- Doc paths, never code: a path that ends in `.md` or starts with `docs/` or `.claude/`.
- A code diff that gets no check at all parks as `no-checks`, unless the diff is risky or has no code paths.

Gates the presets ship in their check rules:

| Preset | `format` | `lint` |
|---|---|---|
| rust | `cargo fmt -- --check` | `cargo clippy -j4 --all-targets -- -D warnings` |
| go | `gofmt -d .` with `format_fails_on_output` | `go vet ./...` |
| csharp | `dotnet format --verify-no-changes --nologo` | none |
| node | none | `bun run lint` |
| ruby | `bundle exec rubocop --only Layout` | `bundle exec rubocop --except Layout` |
| python | `uv run --locked ruff format --check` | `uv run --locked ruff check` |

- A project's own `[[settings.checks]]` replaces the preset's checks, so such a project keeps its gates unchanged.
- `factory presets refresh` updates only a preset `config.toml` the user has not edited. An edited one needs `factory presets refresh --force`.
- `gofmt -d` exits 0 even when it prints a diff, so the go rule sets `format_fails_on_output = true` and any printed diff fails the gate. Copy the flag when you copy the go rule into `[[settings.checks]]`. A project with a committed `vendor/` folder needs its own format command, because `gofmt -d .` also reads `vendor/`.
- Node has no format gate by default. Its builder rules tell the builder to add a `format:check` script and list `bun run format:check` under `format`.

### Knowledge base

| Key | Type | Default | Effect |
|---|---|---|---|
| `kb_path` | string | unset | The KB folder, absolute or starting with `~/`. Unset turns the KB off. When set, builder and reviewer prompts get a KB line and the folder is added as readable, and a refresh runs after each merge. Not blank when set. A relative path, a `..` component and any character other than ASCII letters, digits and `/ . _ - ~` (so no spaces, commas, parentheses, backslashes or glob characters) fail the config load. A `~/` path needs `HOME` when the refresh runs, not at load. The folder is not checked at load. A symlinked folder is resolved to its real path, which must follow the same character rule, and the KB run's Edit and Write grants name that real path. |
| `kb_budget_weighted` | integer | 150000 | Cap on one refresh run. Above 0. |
| `kb_auto_commit` | bool | false | Parsed only. Nothing reads it, and the refresher is told not to commit. |

Turn the KB on only after one manual `factory kb-refresh --job <id>` went well.

### Plan size groups

| Key | Type | Default | Effect |
|---|---|---|---|
| `size_small_max_bytes` | integer | 12288 | A plan under this many bytes is small. Above 0 and below the medium value. |
| `size_medium_max_bytes` | integer | 25600 | Up to this size is medium, bigger is complex. |

These only group jobs in `factory costs` and in the estimate that `factory new` prints.

### Cost markers

Markers name the jobs where a change started, so `factory costs --trend` can compare the cost per changed line before and after. Write each one as a table `[[settings.cost_markers]]`.

| Key | Type | Effect |
|---|---|---|
| `name` | string | At most 40 characters, one line, unique among the markers. |
| `job` | string of digits | The first job id that ran with the change. |

A job id missing from the board cuts at the first board job at or above it, and the report prints the resolved id. A marker past the latest job is skipped with a warning.

```toml
[[settings.cost_markers]]
name = "carry-cap-45k"
job = "022"
```

### Prompt cache

| Key | Type | Default | Effect |
|---|---|---|---|
| `cache_ttl` | `"5m"` or `"1h"` | unset, but `factory project add` writes `"5m"` | Prompt cache lifetime of every agent run. `"5m"` sets `FORCE_PROMPT_CACHING_5M=1`. `"1h"` sets `ENABLE_PROMPT_CACHING_1H=1`. Unset lets `claude` choose, which is 1 hour on a subscription login. |

A 1 hour write costs twice a plain input token and a 5 minute write costs 1.25 times, so `"5m"` suits runs that rarely resume. `"1h"` does not beat a `FORCE_PROMPT_CACHING_5M` exported in the driver's own environment. Each `usage.jsonl` line has `cache_creation_1h` to check the effect.

### Plugins and MCP

| Key | Type | Default | Effect |
|---|---|---|---|
| `builder_plugins` | string list | `["superpowers"]` | Claude Code plugins every builder run loads. Under Codex the same list selects the skills the run sees (see Using Codex). |
| `reviewer_plugins` | string list | `[]` | Plugins every reviewer run loads. Under Codex the same list selects the skills the run sees (see Using Codex). |
| `kb_plugins` | string list | `[]` | Plugins the KB refresher loads. Its `kb-refresh` skill is a user skill, not a plugin, so it needs none. Under Codex the same list selects the skills the run sees (see Using Codex). |

A name is a plugin name such as `superpowers` or a full id such as `superpowers@claude-plugins-official`. Each entry is one non-empty word. Before the first Claude run, the driver reads the installed plugins once with `claude plugin list --json`. Each run then gets `--settings` with `enabledPlugins`, which turns on the role's plugins and turns off every other installed plugin, together with its skills. A plugin that is not installed is skipped, unless it is given as a full id. The defaults keep about 2.5k tokens of unused skill descriptions out of every session.

No agent ever loads an MCP server. Every Claude run gets `--strict-mcp-config` with no `--mcp-config`, so servers from your user config, the project's `.mcp.json`, plugins and claude.ai connectors all stay off. There is no setting to turn this off. Codex runs get `--ignore-user-config` and `features.apps=false` and `features.plugins=false`.

## Checks

`checks` is an array of tables. Write it as `[[settings.checks]]` in `project.toml`.

```toml
[[settings.checks]]
paths    = ["crates/*/**"]
commands = ["cargo check -j4 -p {crate}", "cargo test -j4 -p {crate}"]
format   = ["cargo fmt -p {crate} -- --check"]
lint     = ["cargo clippy -j4 -p {crate} --all-targets -- -D warnings"]
```

How it works (`factory-checks/src/plan.rs`):

- `format` lists commands planned after `commands`; their results show as the `format` gate.
- `format_fails_on_output` (bool, default false) makes this rule's `format` commands also fail when they exit 0 but print to stdout, for a tool that lists or diffs unformatted files without a failing exit code. Stderr alone never fails a command. It does not apply to `commands` or `lint`.
- `lint` lists commands planned after `format`; their results show as the `lint` gate.
- Every rule whose `paths` match a changed file applies. It is not first-match.
- `{crate}` is the cargo package that owns a matching path, read from `cargo metadata`, so `src-tauri` expands to its package name. If `cargo metadata` fails, it falls back to the folder after the first `crates` segment and `checks.md` says so. With several crates the command runs once per crate, in alphabetical order. A command that uses `{crate}` but has no matching crate runs nothing.
- `{dependents}` expands to the direct dependents of the changed packages, alphabetically, at most `dependents_cap` of them. The rest are skipped and `checks.md` names them.
- A changed code path that no rule matches and `unchecked_paths` does not exempt parks the job as `no-checks`, see the gates in `software-factory.md`.
- A path whose `{crate}` or `{dependents}` rule plans no command is uncovered too, and parks the same way. Exempt it with `unchecked_paths`.
- One command must not use both `{crate}` and `{dependents}`. Config validation refuses it. Use two commands instead.
- Duplicate commands run once.
- Every command runs, even after a failure. The default timeout is 900 seconds.
- A failure sends the job back to the builder for a fix round, or parks it when `fix_rounds` is used up.
- Matching is case-sensitive here, unlike `risk_paths`.

In the rust preset's `crates/*/**` rule, `commands` holds `cargo check -j4 -p {crate}`, `cargo test -j4 -p {crate}` and `cargo test -j4 -p {dependents}`, `format` holds `cargo fmt -p {crate} -- --check` and `lint` holds `cargo clippy -j4 -p {crate} --all-targets -- -D warnings`. In its root `src/**` rule, `commands` holds `cargo check -j4` and `cargo test -j4`, `format` holds `cargo fmt -- --check` and `lint` holds `cargo clippy -j4 --all-targets -- -D warnings`. The rust preset covers the root `Cargo.toml` and `Cargo.lock` and exempts generic non-code files. A project that sets `[[settings.checks]]` or `unchecked_paths` replaces the preset value, so copy the preset entries it still wants.

```toml
[[settings.checks]]
paths = ["Cargo.toml", "Cargo.lock"]
commands = ["cargo check -j4"]

[settings]
unchecked_paths = ["LICENSE", "LICENSE-*", "LICENSE.txt", "COPYING", "COPYING.*", ".gitignore", ".gitattributes", ".editorconfig"]
```

Command validation (checked when the engine starts and by `factory project show`):

- An empty command is rejected.
- A `cargo` command must not use `--workspace` or `--all`, and must contain `-j4` or `-j 4`. `-j 3` and `--jobs 4` are rejected. `--all-targets` is fine.
- Other programs pass unchecked.

## Globs

Used by `risk_paths`, `checks`, `code_paths`, `test_paths` and `unchecked_paths` (`factory-core/src/risk.rs`).

- The pattern matches the whole repo-relative path, split on `/`.
- `*` and `?` stay inside one segment. `**` as a whole segment matches zero or more segments. A trailing `**` needs at least one segment, so `a/**` does not match `a`.
- Other characters are literal, including `[...]`.
- `risk_paths`, `code_paths`, `test_paths` and `unchecked_paths` ignore case. `checks` does not.

## The repo override file

`.factory/override.toml` in the repo can add risk paths and checks without touching `project.toml`. It must be committed on the base branch, because the driver reads it from the branch tip. A file on a feature branch or uncommitted is ignored.

```toml
risk_paths = ["db/migrations/**"]

[[checks]]
paths    = ["dashboard/**"]
commands = ["cargo check -j4 --manifest-path dashboard/Cargo.toml"]
```

- Only `risk_paths` and `checks` are allowed. Any other key, bad TOML or a wrong type makes the whole config fail closed.
- The lists are appended after the preset and project lists. Nothing can be removed.
- `.factory/**` is always risky.
- This repo's own `.factory/override.toml` is an example: it marks the gate code as risky and tests the dependents of a changed crate. Tests in `factory-core/src/resolve.rs` fail when a file in `crates/` is neither risky nor on their `NOT_RISKY` list.

## Fail closed

Any problem in the layers gives a config where every path is risky and `degraded` is true, with the base branch kept. A degraded project is blocked: commands that start agents or merge refuse to run. Causes include an unknown key, a wrong type, an invalid value, a bad preset name, a broken preset file and a bad override file. Run `factory project show <name>` and read `problems:` and `status:`.

## Other files in the project folder

- `agents/factory-*.md`: agent file overrides. Order is preset, then project, then the repo's `.factory/agents/`, later wins by file name. Names must be `factory-<a-z0-9->.md`.
- `state/`, `worktrees/`: written by the driver. Do not edit.

## Not in project.toml

- Home settings in `<home>/config.toml`, read by `factoryd`. Missing file means defaults, unknown keys are errors.

  | Key | Default | Validation |
  |---|---|---|
  | `max_parallel` | 2 | 1 to 64 |
  | `listen` | `127.0.0.1:8766` | loopback address, port 0 picks a free one |
  | `daily_budget_weighted` | none | above 0, a UTC-day total over all projects |
  | `draft_stale_hours` | 24 | above 0 |

- Environment variables: `FACTORY_HOME`, `FACTORY_LOCK_WAIT` (seconds, default 15), `FACTORY_BIN` (the `factory` binary `factoryd` starts), `FACTORY_ALLOW_API_KEY=1` (let agents bill an API key instead of the login; the `allow_api_key` setting overrides it per project).
- Fixed in code, not configurable: turn limits (builder 120, reviewer 40, KB 80), the tool allowlists, the series cap of 6 plans, the lease timings (30 minute TTL, 60 second heartbeat).

## Examples

### Minimal

```toml
repo   = "/home/me/code/app"
preset = "rust"

[settings]
base_branch = "main"
```

### Cheaper runs, 5 minute cache

```toml
repo   = "/home/me/code/app"
preset = "rust"

[settings]
base_branch = "main"
cache_ttl = "5m"
fix_rounds = 1
builder_model = "haiku"
```

### Stronger review for big or risky diffs

`reviewer_model_large` is `"claude-opus-5-5"` by default. This lowers the threshold so more diffs get it:

```toml
[settings]
reviewer_large_over_lines = 500
```

To turn the stronger reviewer off, give it the same model as `reviewer_model`:

```toml
[settings]
reviewer_model_large = "claude-sonnet-5-5"
```

### Replace a list and keep the preset entries

The rust preset's `risk_paths` are `**/Cargo.toml`, `**/Cargo.lock`, `build.rs`, `*/build.rs`, `*/*/build.rs`, `**/*auth*`, `**/*secret*`, `**/*credential*` and `.github/**`. Setting the key replaces them, so list them again. A build script nested deeper than two folders is not matched, and its `Cargo.toml` stays risky. `src/build.rs` and `dashboard/src/build.rs` are matched although they are source files, because `*` matches any one whole folder name.

```toml
[settings]
risk_paths = [
  "**/Cargo.toml",
  "**/Cargo.lock",
  "build.rs",
  "*/build.rs",
  "*/*/build.rs",
  "**/*auth*",
  "**/*secret*",
  "**/*credential*",
  ".github/**",
  "src/billing/**",
]
```

### Custom checks, replacing the preset's

```toml
[[settings.checks]]
paths    = ["crates/*/**"]
commands = ["cargo check -j4 -p {crate}", "cargo test -j4 -p {crate}"]

[[settings.checks]]
paths    = ["src/**"]
# Half the workers: the full suite saturates the CPU and heavy dialog tests then time out.
commands = ["yarn tsc --noEmit", "yarn test --run --maxWorkers=50%"]
```

### Rules for builder, reviewer and plans

```toml
[settings]
read_first    = ["CLAUDE.md", "docs/architecture.md"]
builder_rules = [
  "Run `cargo check -j4` and `cargo test -j4 -p <crate> <test_name>`; never use --workspace or --all.",
  "No unwrap in production Rust.",
  "Use the Layout type for every path.",
]
check_hints    = ["cargo check -j4", "cargo test -j4 -p <crate> <test_name>"]
reviewer_rules = ["Judge correctness, error handling and tests against the rules in CLAUDE.md."]
plan_rules     = ["Every plan names a Review Focus section.", "Each task lists the tests it adds."]
```

`read_first` entries are added to the builder prompt of every task, so keep the list short. Do not copy `CLAUDE.md` text into `builder_rules` when `read_first` already names it.

### Strict test gate

```toml
[settings]
require_tests = true
test_paths    = ["**/tests/**", "**/*_test.rs"]
```

### Knowledge base on

```toml
[settings]
kb_path = "~/data/rocket/Nl-knowledge-base/rocketapi"
kb_budget_weighted = 150000
```

### Tickets closed on merge

```toml
[settings]
tickets_on_merge = true
cleanup_on_merge = true
```

Put `Fixes` style issue numbers in the `factory new` feature text. A job that only helps an issue should be created without the number, so the merge does not close it.

## Checking your edit

```bash
factory project show <name>     # resolved settings, plan rules, "problems:" and "status:"
factory project list            # a broken project shows as "disabled: <why>"
```

A new key needs a `factory` and `factoryd` build that knows it. After a rebuild, restart `factoryd` when no job is running, because the running copy keeps the old key list.
