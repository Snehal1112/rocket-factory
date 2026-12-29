<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/lockup-reversed.svg">
    <img src="assets/logo/lockup.svg" alt="rocket-factory" height="88">
  </picture>
</h1>

[![CI](https://github.com/Snehal1112/rocket-factory/actions/workflows/ci.yml/badge.svg)](https://github.com/Snehal1112/rocket-factory/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Snehal1112/rocket-factory)](https://github.com/Snehal1112/rocket-factory/releases)
[![License: MIT](https://img.shields.io/github/license/Snehal1112/rocket-factory)](LICENSE)
![Platforms](https://img.shields.io/badge/platforms-linux%20%7C%20macOS-lightgrey)

A standalone software factory. You describe a feature, and a Rust driver builds it one task at a time, then checks, reviews and merges it, each job in its own git worktree. Agents (`claude -p`, or Codex) write and review the code. The driver runs the checks, makes the commits, decides the merge and keeps the ledger, so no agent ever touches the board or the base branch. A local dashboard shows what it is doing across all your projects.

It was extracted from Rocket's `tools/factory` and now drives several projects at once.

## How it works

You run `/factory` in Claude Code. It interviews you, writes a spec and plans (at most 3 tasks each) and creates one job per plan. The driver then takes over:

1. A builder agent implements the tasks one by one in the job worktree. A task carries on in the previous session when that is recent and small, else it starts fresh.
2. The driver maps the changed paths to check commands (build, test, format, lint) and runs them.
3. A reviewer agent (and optionally a security reviewer) reads the diff. Failed checks or requested changes start a fix round, 2 by default.
4. The driver merges into the base branch, or parks the job as `needs-human` with the reason and the next commands.

## Workflow

In the diagrams, orange marks the driver, a path into the model, or a stop that waits for you. The driver itself spends no LLM tokens.

### Who talks to whom

You design with an agent. After that the Rust driver does the mechanical work and calls a model only where judgment is needed.

![The whole system: you, the CLI, factoryd, the driver, agents, checks, the worktree and the base branch](docs/assets/images/factory-system.svg)

### From idea to queued job

You approve the spec and then the plans. `factory new` checks them, and either refuses or creates one job per plan.

![Planning, from idea to queued job](docs/assets/images/factory-planning.svg)

### From approved plan to merge

The board holds one stage per job. A parked job waits in `needs-human` until you `retry`, `rework`, `approve` or `cancel` it.

![The life of one job, from spec to merged](docs/assets/images/factory-lifecycle.svg)

### Plans run one at a time

A feature with several plans makes one job per plan. A builder starts only after the plan ahead has merged.

![States of one plan in a series](docs/assets/images/factory-series.svg)

### Build, check and review

Agents never talk to the other roles; every exchange goes through the driver. A failed check skips the review and goes back to the builder.

![The build, check and review loop between the driver, builder, checks and reviewer](docs/assets/images/factory-build-loop.svg)

### How an agent is started

Every agent is a headless child process, and the driver chooses its tools, model and limits. There are six roles: builder, code reviewer, spec reviewer, security reviewer, intake drafter and KB refresher. On Claude, only the builder and the KB refresher can start subagents. The builder's limit of 2 helpers is a line in its prompt, not driver code.

![How the driver starts an agent](docs/assets/images/factory-agents.svg)

### Merge or park

The first question that stops the job wins. In a normal round, the diff cap and failed checks already stop the job or start a fix round before the review.

![The merge or park decision](docs/assets/images/factory-merge-decision.svg)

### Queue, one driver per project

`factoryd` queues run requests and starts at most one `factory` child per project. The project lease decides who may work.

![How factoryd runs a queued job](docs/assets/images/factory-supervisor.svg)

### Crate layers

For contributors: the root workspace holds the driver, and the dashboard builds on its own.

![The crate layers](docs/assets/images/factory-crates.svg)

The diagrams come from `docs/assets/factory-explained.html`, which adds notes under each one. It is also published as [How the Rocket Factory Works](https://claude.ai/code/artifact/5ce911a2-eaf6-44b7-9fb5-3f5f38aee114) (a private Claude artifact; its owner decides who can open it).

## What you get

- **Safe merges.** The driver merges a job on its own only when its checks ran and passed and every reviewer approved. A diff on a risk path, a diff with no checks, or one outside its project folder waits for you. A missing or broken config makes every diff risky.
- **Many projects, one home.** Register any git repo, or a subfolder of a monorepo, with a preset (`rust`, `go`, `ruby`, `csharp`, `node`, `python`). Settings layer preset, `project.toml`, then the repo's `.factory/override.toml`.
- **A supervisor and a dashboard.** `factoryd` queues runs, runs projects in parallel, enforces a daily token budget and serves a local API. The dashboard shows every project on one page and can create, approve, retry, rework and cancel jobs.
- **Token control.** A per-job budget, prompt cache lifetime, builder session carry, a stronger reviewer model only for large or risky diffs, and `factory tokens` / `factory costs` reports to check the effect.
- **Ticket hygiene.** After a merge the driver files the spec's follow-ups as GitHub issues, comments on the parent tickets and closes them.
- **Crash safety.** Project and job leases, process groups for every child, and resume of an interrupted builder session.

## Quick start

```bash
cargo build -j4 -p factory-cli -p factory-supervisor     # target/debug/factory, factoryd
claude plugin marketplace add Snehal1112/rocket-factory
claude plugin install factory@rocket-factory             # the /factory command
factory project add /path/to/repo --preset rust
```

Then run `/factory <feature>` inside the repo. The full walk-through, with checks after each step, is [Getting started](docs/guides/getting-started.md).

To upgrade: `git pull`, rebuild, `factory upgrade --dry-run`, then `factory upgrade` with no jobs running, and restart `factoryd`. See [After you update the factory](docs/guides/getting-started.md#15-after-you-update-the-factory).

## Documentation

| I want to | Read |
|---|---|
| Install and run my first feature | [docs/guides/getting-started.md](docs/guides/getting-started.md) |
| Learn every command and recipe in plain words | [docs/guides/factory-user-guide.md](docs/guides/factory-user-guide.md) |
| See how the components, job lifecycle, and dashboard fit together | [docs/diagrams/README.md](docs/diagrams/README.md) |
| Understand the pipeline, gates, merge rules, leases, logging | [docs/reference/software-factory.md](docs/reference/software-factory.md) |
| Look up a `project.toml` setting and its default | [docs/reference/project-toml-reference.md](docs/reference/project-toml-reference.md) |
| Look up the flags of `factory` and `factoryd` | [docs/reference/factory-admin-manual.md](docs/reference/factory-admin-manual.md) |
| Manage projects, presets, upgrades, leases and `factoryd` | [docs/reference/projects-and-supervisor.md](docs/reference/projects-and-supervisor.md) |
| Call the `factoryd` HTTP API | [docs/reference/factoryd-api.md](docs/reference/factoryd-api.md) |
| Run the dashboard | [dashboard/README.md](dashboard/README.md) |
| Cut a release | [docs/operations/releasing.md](docs/operations/releasing.md) |
| Find any other doc | [docs/README.md](docs/README.md) |

Contributors: read [CLAUDE.md](CLAUDE.md) for the build commands, crate layering and rules. The design is in [docs/superpowers/specs/2026-10-16-standalone-software-factory-design.md](docs/superpowers/specs/2026-10-16-standalone-software-factory-design.md).

## License

MIT, see [LICENSE](LICENSE).
