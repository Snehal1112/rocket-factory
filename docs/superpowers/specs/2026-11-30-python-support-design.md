# Python support: a setup step and a `python` preset

Status: approved. Date: 2026-11-30.

## Intent

The factory ships presets for Rust, Go, Ruby, C# and Node, and none for Python. A Python
repository should run the whole pipeline (build, checks, review, merge) with no hand-written
configuration. The solution should last, so the part that prepares a job worktree is a general
engine feature, not a Python special case.

Today a job gets a fresh worktree and the engine installs nothing. Node projects rely on a builder
rule that asks for `bun install`. When an agent skips it, the checks fail for a reason unrelated to
the code and a fix round is spent.

## Goal

Python repositories run the whole factory pipeline through a uv-based preset and a general worktree setup step.

1. A `setup` setting: commands the driver runs in the job worktree to prepare it.
2. A `python` preset built on uv.
3. A Python job builds, checks, reviews and merges after only `factory project add <repo> --preset python`.

## Non-goals

- Presets for Poetry or pip. Such a project can set its own `setup` and `[[checks]]`.
- Virtualenv activation, a shell or environment variables for check or setup commands.
- Adding `setup` to the other presets.
- Type checking (mypy, pyright) in the default checks.
- Changing the built-in test paths and markers.

## Anti-goals

- A project without `setup` behaves differently than before.
- A passing setup command counts as check evidence, so a diff with no check slips through.
- A job whose fix is a dependency change cannot reach the builder because setup keeps failing.

## Approaches

| Approach | Trade-off |
|---|---|
| A. Preset only | Smallest. Nothing prepares a worktree for tools that need an install step. |
| B. Preset plus Python in the built-in test detection | Changes the gate for every project that uses the defaults, to help a setup the preset makes unnecessary. |
| C. Preset plus a `setup` step in the engine | More engine work. Gives a general, long-term way to prepare a worktree. **Chosen**, because the owner wants a long-term solution. `uv` alone would not need it. |

## Part 1: the `setup` step

### Setting

```toml
setup = ["uv sync --locked"]
```

- A list of command strings, default empty. It follows the normal layering: a preset value, then
  `project.toml` (`[settings]`), which replaces the whole list. The repo override file keeps
  accepting only `risk_paths` and `checks`, so it cannot set `setup`. A legacy repo-level
  `config.toml` accepts it like any other key (builder check call).
- Commands run like check commands: split on whitespace, no shell, working directory is the job
  workdir (the project subfolder in a monorepo), own process group, the same 900 s time limit.
- Commands run in list order and stop at the first failure.
- The same validation as check commands applies (not empty, the cargo rules). It happens at engine
  start.
- A fail-closed config has no setup commands.
- Setup commands add nothing to the builder allowlist, because the driver runs them itself.
- `uv` and `uvx` are never derived into the builder allowlist from check commands or hints, because
  `uv run` starts any program. A `builder_allow` entry may still name them. Other launchers, such
  as `poetry`, `npx` or `make`, are still derived as today. The allowlist is not a sandbox.
- The key is listed in the commented settings block of `project.toml`.

### Before the build

- Setup runs in the build stage, before the builder starts, while the job has no commit yet and no
  rework is pending. So a first build and a `factory retry` run it, and a `factory rework` does not,
  with or without plan tasks.
- A failure parks the job with the new kind `setup-failed`. The park shows the command and the
  trimmed output. No agent has run, so no tokens are spent. `factory retry` resumes at build,
  `factory rework` and `factory cancel` stay open, and `approve` is not offered.
- The park saves the failing command and its output in the job folder, and a rework of a
  `setup-failed` park hands them to the builder together with the note.
- Later build rounds (fix rounds, rework) do not run this step, so a broken dependency file can
  still reach the builder that has to fix it.

### Before checks

- Every checks run that has at least one planned command runs setup first. That includes fix rounds
  and the final checks. A diff with no planned command runs no setup.
- A failed setup command is reported as a failed check, the check commands are skipped, and the
  normal path follows: a fix round, or a `checks-failed` park when the rounds are used up.
- A passing setup command adds no `PASS` line and no check result, so it never counts as evidence.
  It is logged, and a note in `checks.md` is allowed.
- There is no new gate card. A setup failure is recorded under the `checks` gate, both here and
  before the build. `format` and `lint` show as not run, with the reason that setup failed.

### Clean worktree

Setup must leave tracked and untracked, non-ignored files as it found them, because the driver
commits every non-ignored change. When the worktree was clean before setup and is dirty after, the
setup counts as failed and the message names the changed paths. The driver then restores the
worktree to its state before setup, which is safe because it was clean, so a retry or a fix round
never commits setup's leftovers.

### Compatibility

Board JSON gets no required field. The dashboard learns the `setup-failed` park kind, including the
retry and rework rules it mirrors.

## Part 2: the `python` preset

New folder `crates/factory-core/presets/python/` with `config.toml` and the six agent files.

### Project requirements

- `pyproject.toml` and a committed `uv.lock`.
- `pytest` and `ruff` as dependencies in uv's default `dev` group.
- At least one test. pytest exits with a failure when it collects none.
- `.gitignore` covers `.venv/` and `__pycache__/`.
- `uv` on the machine. uv fetches the Python version the project asks for.

A project with extras, other dependency groups or another layout overrides `setup` and the checks.
As with the other presets, a diff that touches only files outside the check paths, such as data
files, parks as `no-checks` unless the project maps them.

### Config

| Key | Value |
|---|---|
| `setup` | `uv sync --locked` |
| check paths | at any depth: `*.py`, `*.pyi`, `pyproject.toml`, `uv.lock`, `.python-version`, `ruff.toml`, `.ruff.toml`, `pytest.ini`, `setup.cfg`, `tox.ini`, `requirements*.txt`, `py.typed`, `MANIFEST.in` |
| `commands` | `uv run --locked pytest` |
| `format` | `uv run --locked ruff format --check` |
| `lint` | `uv run --locked ruff check` |
| `risk_paths` | `pyproject.toml` and `uv.lock` (root and nested), `setup.py` (root and nested), `.python-version`, `**/migrations/**`, `**/alembic/**`, `**/settings*.py`, `.env*` (root and nested), `**/*auth*`, `**/*secret*`, `**/*credential*`, `**/Dockerfile`, `.github/**` |
| `test_paths` | `**/tests/**`, `**/test_*.py`, `**/*_test.py` |
| `test_markers` | `def test_`, `class Test` |
| `unchecked_paths` | the license and git dotfile exemptions the `rust` preset uses |
| `read_first` | `CLAUDE.md` |
| `check_hints` | the three check commands |
| `builder_allow` | `Bash(uv run --locked pytest:*)`, `Bash(uv run --locked ruff:*)`, `Bash(uv add:*)`, `Bash(uv sync:*)` |

The existing allowlist test that rejects any preset rule containing `add` changes to reject
`git add`, so that `uv add` is allowed. It still rejects every other word it rejects today.

Builder rules: use `uv` for every Python command and add dependencies with `uv add`, which keeps
`uv.lock` current; run tests and ruff only as `uv run --locked ...`, because other `uv run`
commands are refused; type-hint new code; never
write a bare `except` or swallow an error; keep `.venv/` and `__pycache__/` out of git.

Reviewer rules: judge correctness, error handling, typing, test quality and the project's own rules
in `CLAUDE.md`.

The agent files follow the `node` ones with the stack text rewritten. The security reviewer looks at
`pickle` and unsafe `yaml.load`, `eval` and `exec`, `subprocess` with `shell=True`, SQL built from
strings, path joins on input, disabled template escaping, disabled TLS verification, missing
authorization on new routes, secrets in code or logs, and new dependencies.

### Registration

- Add the preset to `PRESET_NAMES` and `embedded`, and update the tests that count preset files or
  list preset paths (`preset.rs`, `presets_refresh.rs`, `agent_lint.rs`).
- Existing homes get it through the normal seed and `factory presets refresh`.

## Docs

`README.md`, `project-toml-reference.md` (the `setup` key, the preset, the gate table),
`software-factory.md` (setup step, park kind, builder permissions), `projects-and-supervisor.md`,
the getting-started and user guides (including the `uv` prerequisite) and
`journeybook/src/data/reference.ts`.

## Testing

- Setup: engine tests for order and stop on failure, the pre-build park, no pre-build run after the
  first commit, a failure at checks time, no evidence from a passing setup, no run for a diff with
  no planned command, the dirty worktree failure, and an unchanged flow with empty `setup`.
- Preset: parses, ships its gates, classifies the risk paths, recognises pytest tests.
- Manual: one small uv project goes through a real job to merge.

## Acceptance criteria

- `setup` commands run in order before the first build, before a retried first build and before every checks run with a planned command.
- A failed setup before the build parks the job as `setup-failed` with no agent run, and a rework of it gives the builder the output.
- A failed setup at checks time is a failed check, and a passing one never counts as check evidence.
- Setup that dirties a clean worktree fails and the worktree is restored.
- A project without `setup` behaves as before.
- `factory project add <repo> --preset python` gives uv setup, pytest and ruff gates, Python risk paths and pytest test detection.

## Decisions

- How may the Python builder use uv, given that `uv run` starts any program and so passes the ban
  on `git` and `rm`? Options: narrow `uv` rules, allow bare `uv`. Chosen: narrow rules. This is not
  a sandbox, since tests still run any code, as with `cargo test`. Decided by: user
- May the python preset allow `uv add`, which the current allowlist test refuses? Options: narrow
  the test to `git add`, drop `uv add`. Chosen: narrow the test. Decided by: user
- Should derivation become default-deny, since other launchers also start any program? Options:
  stop deriving `uv` only and file an issue, default-deny for all presets now. Chosen: `uv` only.
  Other launchers stay as today and a GitHub issue tracks the rest. Decided by: user

## Delivery

Two plans, in order: the `setup` step, then the `python` preset.

## Left to the builder

Names of functions and tests, the wording of agent files, docs and messages, and where the setup
runner lives (next to the check runner is the natural place).
