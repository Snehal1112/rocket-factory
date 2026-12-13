# Safe auto-merge 2: the override file

> **Spec:** docs/superpowers/specs/2026-12-13-safe-auto-merge-design.md
> **Executor:** a person or a Claude session commits this plan directly on `main`. It is not a factory job, because `.factory/**` has no check rule and such a job would park as `no-checks`.

**Goal:** Changes to the factory's safety code wait for the owner, and a changed crate also tests the crates that use it.

**Commit:** feat(config): guard safety code, test dependents

**Architecture:** `.factory/override.toml` only adds to the project's settings, and the driver reads it from the tip of `main`. A test resolves the real file and checks every listed path.

**Tech Stack:** TOML, Rust.

## Global Constraints

- Start only after the review range plan is merged and the new `factory` is installed.
- Run cargo with `-j4` and `-p <crate>`; never `--workspace` or `--all`.
- The file holds only `risk_paths` and `checks`. Any other key fails the config closed.
- Commit through the `dev-workflow-skills:1-git-commit` skill.

## File Structure

| File | Responsibility |
|---|---|
| `.factory/override.toml` (new) | the risk paths and the dependents check |
| `crates/factory-core/src/resolve.rs` | the test, in its tests module |
| `docs/reference/project-toml-reference.md` | one sentence that points to the file as an example |

## Review Focus

1. A listed file is renamed. The list must not lose it in silence. Pinned by `the_repo_override_lists_only_real_paths`.
2. A typo in the file makes every job risky. The test must fail first. Pinned by `the_repo_override_resolves`.
3. A new gate file is added and nobody lists it. The test must name it. Pinned by `every_crate_file_is_classified`.

---

### Task 1: The file and its tests

**Files:**
- Create: `.factory/override.toml`
- Modify: `crates/factory-core/src/resolve.rs` (tests module), `docs/reference/project-toml-reference.md`

**Interfaces:**
- Consumes: `resolve`, `Tip::with_override`, `FACTORY_OVERRIDE_REL_FILE`, `env()` from the tests module.
- Produces: the settings every later job of this repo runs with.

- [x] **Step 1: Write the failing tests.** Both read the file at `CARGO_MANIFEST_DIR/../../` joined with `FACTORY_OVERRIDE_REL_FILE`.

```rust
#[test]
fn the_repo_override_resolves() {
    let r = resolve(&env().home, "p", &Tip::with_override(&repo_override())).expect("resolve");
    assert!(r.problems.is_empty(), "{:?}", r.problems);
    for path in [
        "crates/factory-engine/src/review.rs",
        "crates/factory-core/src/board.rs",
        "crates/factory-core/presets/go/agents/factory-builder.md",
    ] {
        let class = crate::risk::classify_paths(&[path], &r.config);
        assert_eq!(class, crate::risk::DiffClass::Risky, "{path}");
    }
    assert!(r.config.checks.iter().any(|c| c.paths == ["crates/*/**"]
        && c.commands == ["cargo test -j4 -p {dependents}"]));
}
```

`the_repo_override_lists_only_real_paths` parses the file and checks each `risk_paths` entry: an entry that ends in `/**` names an existing folder, and any other entry an existing file.

`every_crate_file_is_classified` walks every crate folder in `crates/`, leaves out `crates/<crate>/tests/`, and collects each file of any type as a repo-relative path. A helper `fn unclassified(files: &[String], config: &Config, not_risky: &[&str]) -> Vec<String>` returns the files that `classify_paths` does not call risky and that are not in `not_risky`. The config is the resolved one, so the preset's own risk paths count, for example `**/Cargo.toml`. The test asserts that the helper returns nothing for the real files, that no `NOT_RISKY` entry is risky, and that every entry exists. Its message says: `classify these files in .factory/override.toml or in NOT_RISKY`.

`a_new_gate_file_is_reported` calls `unclassified` with `crates/factory-engine/src/approve.rs` and `crates/factory-cli/assets/prompt.md`, which are on neither list, and expects exactly those two paths back.

`NOT_RISKY` is a sorted `const NOT_RISKY: &[&str]` in the tests module. `resolve.rs` is on the risk list, so a change to the constant waits for the owner. Fill it with today's unlisted files after reading their names. A file that decides a gate result goes to the owner as a question instead of into the list.

- [x] **Step 2: Run them to see them fail**

Run: `cargo test -j4 -p factory-core resolve`
Expected: FAIL in the new tests, the file does not exist.

- [x] **Step 3: Create the file.**

```toml
# Extra rules for factory jobs on this repo. The driver reads this file from the tip of main.
# It can only add to the project's settings.

# A change to these files can weaken a gate, so it waits for the owner.
risk_paths = [
  "crates/factory-agent/src/claude.rs",
  "crates/factory-agent/src/spec.rs",
  "crates/factory-checks/src/plan.rs",
  "crates/factory-checks/src/run.rs",
  "crates/factory-checks/src/workspace.rs",
  "crates/factory-cli/src/commands.rs",
  "crates/factory-core/assets/**",
  "crates/factory-core/presets/**",
  "crates/factory-core/src/board.rs",
  "crates/factory-core/src/budget.rs",
  "crates/factory-core/src/cargo_lock.rs",
  "crates/factory-core/src/config.rs",
  "crates/factory-core/src/gate.rs",
  "crates/factory-core/src/preset.rs",
  "crates/factory-core/src/resolve.rs",
  "crates/factory-core/src/risk.rs",
  "crates/factory-core/src/verdict.rs",
  "crates/factory-engine/src/agents_file.rs",
  "crates/factory-engine/src/build.rs",
  "crates/factory-engine/src/cargo_risk.rs",
  "crates/factory-engine/src/checks_stage.rs",
  "crates/factory-engine/src/combine.rs",
  "crates/factory-engine/src/decide.rs",
  "crates/factory-engine/src/merge.rs",
  "crates/factory-engine/src/park.rs",
  "crates/factory-engine/src/permissions.rs",
  "crates/factory-engine/src/retry.rs",
  "crates/factory-engine/src/review.rs",
  "crates/factory-engine/src/runloop.rs",
  "crates/factory-engine/src/scope.rs",
  "crates/factory-engine/src/series_guard.rs",
  "crates/factory-engine/src/setup.rs",
  "crates/factory-engine/src/spec_check.rs",
  "crates/factory-engine/src/specs.rs",
  "crates/factory-engine/src/sync.rs",
  "crates/factory-engine/src/tipfiles.rs",
  "crates/factory-git/src/diff.rs",
  "crates/factory-git/src/merge.rs",
  "crates/factory-git/src/repo.rs",
  "crates/factory-git/src/sign.rs",
  "crates/factory-supervisor/src/admit.rs",
  "crates/factory-supervisor/src/api/write.rs",
  "crates/factory-supervisor/src/queue.rs",
  "crates/factory-supervisor/src/request.rs",
  "crates/factory-supervisor/src/token.rs",
  "scripts/install.sh",
  "scripts/release.sh",
]

# A changed crate also tests the crates that use it.
[[checks]]
paths = ["crates/*/**"]
commands = ["cargo test -j4 -p {dependents}"]
```

- [x] **Step 4: Run the tests**

Run: `cargo test -j4 -p factory-core`
Expected: PASS, 0 failed.

- [ ] **Step 5: Commit, then check the live settings**

Run: `factory project show rocket-factory`
Expected: the 47 paths are in `risk_paths`, the dependents command is in `checks`, and no problem is printed.

Next plan: none
