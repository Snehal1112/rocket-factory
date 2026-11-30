# Python Preset Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **Spec:** docs/superpowers/specs/2026-11-30-python-support-design.md

> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** Ship a uv-based `python` preset, so a Python repository runs the whole pipeline after `factory project add <repo> --preset python`.

**Commit:** feat(presets): add the python preset

**Architecture:** A sixth embedded preset under `crates/factory-core/presets/python/`, registered like the others. It uses the `setup` key the driver already runs. No engine change.

**Tech Stack:** Rust, TOML, Markdown agent files, uv, pytest, ruff.

## Global Constraints

- The preset requires `pyproject.toml`, a committed `uv.lock`, pytest and ruff in uv's default `dev` group, at least one test, a `.gitignore` covering `.venv/` and `__pycache__/`, and `uv` on the machine.
- The other five preset folders stay byte for byte as they are.
- cargo commands are per crate with `-j4`, never `--workspace` or `--all`, never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")`.

## Review Focus

1. A pytest file outside `tests/`, such as `src/pkg/test_x.py` with `async def test_x`: the user expects it to count as a test, and `src/contest_utils.py` not to. Pinned by `the_python_preset_recognises_pytest_tests`.
2. Nested manifests and Django settings, such as `services/api/uv.lock` and `app/settings_prod.py`: the user expects them to be risky. Pinned by `the_python_preset_marks_risky_paths`.
3. A diff that touches only tool config, such as `.python-version` or `requirements-dev.txt`: the user expects checks to run and no `no-checks` park. Pinned by `the_python_preset_covers_its_config_files`.
4. A home seeded by an older version: the user expects `factory presets refresh` to write the Python files and change nothing else. Pinned by `refresh_adds_the_python_preset_to_an_older_home`.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-core/presets/python/config.toml`, `agents/*.md` | the preset |
| `crates/factory-core/src/preset.rs` | registration and preset tests |
| `crates/factory-cli/tests/presets_refresh.rs`, `agent_lint.rs` | preset file lists |
| `README.md`, `docs/`, `journeybook/src/data/reference.ts` | docs |

### Task 1: The preset and its registration

**Files:**
- Create: `crates/factory-core/presets/python/config.toml`, `crates/factory-core/presets/python/agents/factory-{builder,code-reviewer,intake-drafter,kb-refresher,security-reviewer,spec-reviewer}.md`
- Modify: `crates/factory-engine/src/permissions.rs` (tests only), `crates/factory-cli/tests/tool_map.rs`, `crates/factory-core/src/preset.rs`, `crates/factory-cli/tests/presets_refresh.rs`, `crates/factory-cli/tests/agent_lint.rs`

**Interfaces:**
- Consumes: the `setup` config key, and that `uv` is never derived into the builder allowlist.
- Produces: preset name `python`, last in `PRESET_NAMES: [&str; 6]`.

- [ ] **Step 1: Read** `preset.rs` (the `NODE` static and its tests), the six `node` agent files, and every list of preset paths found by `grep -rn 'csharp' crates dashboard/src`.

- [ ] **Step 2: Write the failing tests** in the tests module of `preset.rs`.

```rust
fn python_config() -> Config {
    Config::parse(embedded("python").expect("python").config).expect("parse")
}

#[test]
fn the_python_preset_ships_its_setup_and_gates() {
    let cfg = python_config();
    assert!(!cfg.degraded);
    assert_eq!(cfg.setup, ["uv sync --locked"]);
    assert_eq!(cfg.checks.len(), 1);
    assert_eq!(cfg.checks[0].commands, ["uv run --locked pytest"]);
    assert_eq!(cfg.checks[0].format, ["uv run --locked ruff format --check"]);
    assert_eq!(cfg.checks[0].lint, ["uv run --locked ruff check"]);
}

#[test]
fn the_python_preset_recognises_pytest_tests() {
    let cfg = python_config();
    for path in ["tests/a.py", "pkg/tests/b.py", "src/pkg/test_x.py", "src/x_test.py"] {
        assert!(crate::gate::has_test_path(&[path], &cfg), "{path}");
    }
    assert!(!crate::gate::has_test_path(&["src/contest_utils.py"], &cfg));
    for line in ["+def test_x():", "+async def test_x():", "+class TestX:"] {
        assert!(crate::gate::has_test_marker(line, &cfg), "{line}");
    }
    assert!(!crate::gate::has_test_marker("+def contest():", &cfg));
}

#[test]
fn the_python_preset_marks_risky_paths() {
    let cfg = python_config();
    let class = |p: &str| crate::risk::classify_paths(&[p], &cfg);
    for path in [
        "pyproject.toml",
        "services/api/uv.lock",
        "setup.py",
        ".python-version",
        "app/migrations/0001.py",
        "alembic/env.py",
        "app/settings_prod.py",
        ".env.local",
        "app/auth.py",
        "docker/Dockerfile",
        ".github/workflows/ci.yml",
    ] {
        assert_eq!(class(path), crate::risk::DiffClass::Risky, "{path}");
    }
    assert_eq!(class("app/views.py"), crate::risk::DiffClass::Normal);
}

#[test]
fn the_python_preset_covers_its_config_files() {
    let paths: Vec<String> = [
        "a.py", "pkg/a.pyi", "pyproject.toml", "uv.lock", ".python-version", "ruff.toml",
        ".ruff.toml", "pytest.ini", "setup.cfg", "tox.ini", "requirements-dev.txt",
        "src/pkg/py.typed", "MANIFEST.in", "LICENSE", ".gitignore",
    ]
    .iter()
    .map(|p| p.to_string())
    .collect();
    assert!(crate::gate::uncovered_code_paths(&paths, &python_config()).is_empty());
}
```

In the tests module of `crates/factory-engine/src/permissions.rs`:

```rust
#[test]
fn the_python_preset_grants_only_narrow_uv_rules() {
    let text = factory_core::preset::embedded("python").expect("python").config;
    let tools = builder_allowed_tools(&Config::parse(text).expect("parse"));
    let uv: Vec<&str> = tools
        .iter()
        .map(String::as_str)
        .filter(|t| t.contains("uv"))
        .collect();
    assert_eq!(
        uv,
        [
            "Bash(uv run --locked pytest:*)",
            "Bash(uv run --locked ruff:*)",
            "Bash(uv add:*)",
            "Bash(uv sync:*)"
        ]
    );
}
```

In the same module, in `allowlist_never_contains_commit_add_push_rm_curl`, replace the entry `"add"` of the banned words with `"git add"` and keep every other word. In `tool_map.rs`, change the agent file count from 30 to 36 and its message to six presets.

In `presets_refresh.rs`: `refresh_adds_the_python_preset_to_an_older_home`, built as the existing refresh tests: seed a home, delete `presets/python`, run `factory presets refresh`, assert the 7 `python/` files are reported as written and no file is updated or refused. Add `python` to every preset name and path list in that file.

- [ ] **Step 3: Run them to see the failure**

Run: `cargo test -j4 -p factory-core python_preset`
Expected: FAIL with the panic message `python`.

- [ ] **Step 4: Write `config.toml`**

```toml
# Preset: Python project (uv, pytest, ruff). Edit this file in ~/.factory/presets/python/ to change every project that uses it.
risk_paths = [
  "**/pyproject.toml",
  "**/uv.lock",
  "**/setup.py",
  "**/.python-version",
  "**/migrations/**",
  "**/alembic/**",
  "**/settings*.py",
  "**/.env*",
  "**/*auth*",
  "**/*secret*",
  "**/*credential*",
  "**/Dockerfile",
  ".github/**",
]
setup = ["uv sync --locked"]
test_paths = ["**/tests/**", "**/test_*.py", "**/*_test.py"]
test_markers = ["def test_", "class Test"]
unchecked_paths = ["LICENSE", "LICENSE-*", "LICENSE.txt", "COPYING", "COPYING.*", ".gitignore", ".gitattributes", ".editorconfig"]
read_first = ["CLAUDE.md"]
builder_rules = [
  "Use `uv` for every Python command, and add dependencies with `uv add` so `uv.lock` stays current.",
  "Run tests and ruff only as `uv run --locked ...`, because other `uv run` commands are refused.",
  "Type-hint new code.",
  "Never write a bare `except` or swallow an error.",
  "Keep `.venv/` and `__pycache__/` out of git.",
]
check_hints = ["uv run --locked pytest", "uv run --locked ruff format --check", "uv run --locked ruff check"]
builder_allow = ["Bash(uv run --locked pytest:*)", "Bash(uv run --locked ruff:*)", "Bash(uv add:*)", "Bash(uv sync:*)"]
reviewer_rules = [
  "Judge correctness, error handling (no swallowed exceptions), typing, test quality and the project's own rules in CLAUDE.md.",
]

[[checks]]
paths = [
  "**/*.py",
  "**/*.pyi",
  "**/pyproject.toml",
  "**/uv.lock",
  "**/.python-version",
  "**/ruff.toml",
  "**/.ruff.toml",
  "**/pytest.ini",
  "**/setup.cfg",
  "**/tox.ini",
  "**/requirements*.txt",
  "**/py.typed",
  "**/MANIFEST.in",
]
commands = ["uv run --locked pytest"]
format = ["uv run --locked ruff format --check"]
lint = ["uv run --locked ruff check"]
```

- [ ] **Step 5: Write the agent files and register the preset**

Copy the six `node` agent files and rewrite only the stack text; keep frontmatter, rules markers and every shared rule unchanged. Stack text per file:

| File | Stack text must cover |
|---|---|
| builder | a Python project on uv; run `uv sync --locked` is already done by the driver before the first build, so run `uv run --locked pytest`, `uv run --locked ruff format` and `uv run --locked ruff check` for what you touch; add dependencies with `uv add` |
| code-reviewer | swallowed exceptions, mutable default arguments, resources without a context manager, blocking calls in async code, missing type hints, tests that would fail without the change |
| security-reviewer | `pickle` and unsafe `yaml.load`, `eval` and `exec`, `subprocess` with `shell=True`, SQL built from strings, path joins on input, disabled template escaping, disabled TLS verification, missing authorization on new routes, secrets in code or logs, new dependencies in `pyproject.toml` |
| spec-reviewer | name the modules and files that change, give the exact `uv run --locked pytest` command for each test |
| intake-drafter, kb-refresher | the same Python wording wherever the node file names its stack |

Add a `PYTHON` static to `preset.rs`, the `embedded` arm and the `PRESET_NAMES` entry. Raise the file counts in the existing tests by 7 (35 to 42, 34 to 41, 32 to 39), add `"python"` to the loops that list the other presets, and add the Python agent paths to every per-preset list in `agent_lint.rs`.

- [ ] **Step 6: Run the tests**

Run: `cargo test -j4 -p factory-core`, `cargo test -j4 -p factory-engine permissions`, `cargo test -j4 -p factory-cli --test presets_refresh`, `cargo test -j4 -p factory-cli --test agent_lint`, `cargo test -j4 -p factory-cli`
Expected: all pass, including the new tests.

- [ ] **Step 7: Format and lint** `factory-core`, `factory-engine` and `factory-cli`.

### Task 2: Document the Python preset

**Files:**
- Modify: `README.md`, `docs/reference/project-toml-reference.md`, `docs/reference/projects-and-supervisor.md`, `docs/guides/getting-started.md`, `docs/guides/factory-user-guide.md`, `journeybook/src/data/reference.ts`
- Test: `crates/factory-cli/tests/preset_docs.rs` (new)

**Interfaces:**
- Consumes: the `python` preset.

- [ ] **Step 1: Read** every place that lists the presets: `grep -rn 'csharp' README.md docs/reference docs/guides journeybook/src`.

- [ ] **Step 2: Write the failing test** in `preset_docs.rs`:

```rust
use factory_core::preset::PRESET_NAMES;

#[test]
fn the_docs_name_every_preset() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for file in [
        "README.md",
        "docs/reference/project-toml-reference.md",
        "docs/reference/projects-and-supervisor.md",
        "docs/guides/getting-started.md",
        "docs/guides/factory-user-guide.md",
        "journeybook/src/data/reference.ts",
    ] {
        let text = std::fs::read_to_string(root.join(file)).expect(file);
        for name in PRESET_NAMES {
            assert!(text.contains(name), "{file} does not name {name}");
        }
    }
}
```

- [ ] **Step 3: Run it to see the failure**

Run: `cargo test -j4 -p factory-cli --test preset_docs`
Expected: FAIL with `README.md does not name python`.

- [ ] **Step 4: Update the docs**

Add `python` to every list of presets. Add the gate table row (`uv run --locked ruff format --check`, `uv run --locked ruff check`). In getting started add the `uv` prerequisite row (check `uv --version`), say that the builder may run only the narrow `uv` commands and that other tools need a `builder_allow` entry (a project value replaces the preset list), the `--preset python` sentence, and the project requirements from Global Constraints. In the user guide add the preset table row with its risky paths and check commands.

- [ ] **Step 5: Run the test**

Run: `cargo test -j4 -p factory-cli --test preset_docs`
Expected: 1 test passes.

- [ ] **Step 6: Format and lint** `factory-cli`.

Next plan: none
