# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

This is rocket-factory, the standalone software factory: a Rust driver workspace at the repo root and a local dashboard in `dashboard/` (its own workspace). It was extracted from Rocket's `tools/factory` and `tools/factory-server` with history. Read `docs/reference/software-factory.md` first for the pipeline, job model, merge rules and dashboard. Do not repeat it here. Every `project.toml` setting, with defaults and examples, is in `docs/reference/project-toml-reference.md`. A new user starts with `docs/guides/getting-started.md` (build, PATH, install, register, first run). The design for the standalone version is `docs/superpowers/specs/2026-10-16-standalone-software-factory-design.md`.
`docs/README.md` indexes every doc by purpose and says which one to read for which question. Start there, then open only the doc you need.
Use [`docs/diagrams/README.md`](docs/diagrams/README.md) to trace the system architecture, job lifecycle, and dashboard data flow to their source files.
Releases go through `scripts/release.sh` and `docs/operations/releasing.md`; never tag by hand.

## Commands

Run from the repo root. Always `-j4`, never `--workspace` or `--all`, never set `CARGO_TARGET_DIR`. Rocket's hooks enforced these, and this repo has no hooks yet, so follow them by hand.

```bash
cargo check -j4
cargo test -j4 -p factory-engine                 # one crate
cargo test -j4 -p factory-cli --test e2e         # one integration test file
cargo test -j4 -p factory-core <test_name>       # one test
cargo build -j4 -p factory-cli                   # binary: target/debug/factory
cargo test -j4 -p factory-supervisor             # factoryd
./scripts/clean-build.sh                         # clears old build files after a version change; stop factoryd first
cargo run -j4 --manifest-path dashboard/Cargo.toml -- --root <checkout> --port 8765   # dashboard, one project
cargo run -j4 --manifest-path dashboard/Cargo.toml -- --home ~/.factory --port 8765     # dashboard, every project via factoryd's API
```

## Crate layering

```
factory-core    domain rules plus home, project and preset loading: board, ledger, config, risk, verdict, budget (no I/O crate deps)
factory-git     git2 layer: worktrees, diffs, squash merge (never shell out to git)
factory-telemetry  structured logging: tracing layers, redaction, rotating log file (no factory deps)
factory-procgroup  process groups for agent and check children, the `children-<owner>.json` registry, the leftover reaper and the shutdown signal handler (deps `libc`, `signal-hook`)
factory-agent   runs `claude -p` headless, parses the stream, writes usage and events
factory-checks  maps changed paths to check commands and runs them
factory-engine  the run loop: build, checks, review, decide, merge, sync, series (uses all five)
factory-cli     clap commands over the engine (`factory new|run|status|approve|rework|cancel|cleanup|tokens|tickets|project`)
factory-supervisor  `factoryd`: queue of run requests, one `factory` child per project, adopts children after a restart
```

- The workspace has eight traits: `AgentRunner` and `AgentStream` (factory-agent), `Tracker` and `WorkSource` (factory-engine), `BaseTipFiles` (factory-core), `FactoryCli` and `Spawner` (factory-supervisor), `LineSink` (factory-telemetry). `AgentRunner`, `Tracker`, `WorkSource`, `FactoryCli`, `Spawner` and `BaseTipFiles` have fakes in tests; `LineSink` has the in-memory `Memory` sink behind `factory_telemetry::capture`, which tests use; `AgentStream` has only real implementations. Of the engine's own ports only `AgentRunner` (`factory-agent/src/runner.rs`), `Tracker` (`tracker.rs`) and `WorkSource` (`work_source.rs`, the source of the intake pass) sit behind traits; `tipfiles.rs` implements `BaseTipFiles` for the resolver. Git is the concrete `factory_git::Repo`, and checks (`factory_checks`) and `procinfo.rs` are called directly. `ports.rs` holds no traits, only error mappers and board/ledger helpers on `Engine`. For new agent or tracker logic use the existing trait; do not assume a fake exists for git or checks.
- `runloop.rs` drives one job through the stages (`tick.rs` only ticks plan checkboxes after a merge). `decide.rs` holds the merge/fix/needs-human choice, `tasks.rs` the per-task builder loop, `series.rs` and `specs.rs` the multi-plan series.
- Board, ledger and events are written only by the driver. Agents never touch them. Board JSON must stay compatible with `factory-server` (`dashboard/`, separate workspace), so add fields as optional. The dashboard has a `--home` mode that holds the API token server-side (`dashboard/README.md`); keep the token out of every reply.
- A new file in `crates/` outside `tests/` must be classified: list it in `.factory/override.toml` when it can weaken a gate, else in `NOT_RISKY` in `factory-core/src/resolve.rs`. A test fails until it is.
- The repo-level config is `.claude/factory/config.toml`. A missing or broken config must make every diff risky, so never default it to permissive.
- `factory-cli/tests/agent_lint.rs` lints the preset agent files in `crates/factory-core/presets/<preset>/agents/`. Run it after editing an agent file. On Claude the agents reach the CLI through `--agents <job folder>/agents.json`; the driver writes no agent file into a worktree (`factory-engine/src/agents_file.rs`).

## Ticket hygiene

- `factory tickets <id> [--dry-run]` and the setting `tickets_on_merge` (default true, a valid `Config` key) are documented in `docs/reference/software-factory.md` (Ticket hygiene). Logic lives in `factory-engine/src/tickets.rs`, the `Tracker` port and the `gh` implementation in `tracker.rs`; `factory-core/src/commitmsg.rs` parses issue refs.
- The step runs after a merge in `merge.rs` and must never change the merge result: report failures to the ledger, stderr and events. Rocket's real `config.toml` is a test fixture in `factory-core/tests/fixtures/`; refresh it when Rocket's changes.
- Only `git` may not be shelled out to. `gh` is allowed, behind the port.

## Home, projects and leases

- `docs/reference/projects-and-supervisor.md` documents the factory home (`$FACTORY_HOME`, else `~/.factory`), presets, `factory --project <name>`, the project lease and `factoryd`. Read it before touching `factory-core` (`home`, `project`, `preset`, `layout`) or `factory-supervisor`. The `factoryd` HTTP API is in `docs/reference/factoryd-api.md`.
- Paths reach the driver only through `Layout`. `factory-cli/tests/no_hardcoded_paths.rs` fails on hardcoded ones.
- Process checks (does a pid exist, is it a zombie, when did it start) go through `factory-engine/src/procinfo.rs` only, built on `sysinfo`, for Linux and macOS alike. It refreshes only the pid it asks about. macOS reports an unreaped zombie as gone, Linux as a zombie; neither is alive. Never read `/proc` directly.
- `factory-agent` ships a `fake-claude` binary that tests use instead of the real `claude`.

## Carried over from Rocket

`.claude/` holds `factory/config.toml` and `settings.json`. Only `.claude/factory/config.toml` is read by tests; it is Rocket's old config, kept for them, and `settings.json` holds the Claude settings; the presets in `crates/factory-core/presets/` replaced it for registered projects. The Rocket copy `commands/factory.md` was removed, so the only command is `factory-core/assets/global-command.md`, which `factory install` writes, and `factory-cli/tests/agent_lint.rs` pins its text. The prose docs `software-factory.md` and `getting-started.md` live in `docs/reference/` and `docs/guides/`.
