# Presets Refresh Build Warning Implementation Plan

> **Spec:** docs/superpowers/specs/2026-12-18-presets-refresh-build-warning-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** `factory presets refresh` refuses to copy preset text from a build that is older than the presets in its source checkout.

**Commit:** feat(presets): refuse refresh from a stale build

**Architecture:** `factory-core` compares the preset text built into the binary with the files under `<CARGO_MANIFEST_DIR>/presets` and lists the files that differ. `factory-cli` calls that check before `preset::refresh` and refuses unless `--allow-stale` is given.

**Tech Stack:** Rust, `tempfile` (already a dev-dependency of both crates), clap.

## Global Constraints

- The check only reads files. It never writes, and never runs `git`.
- A source folder that does not exist makes the check pass.
- The `legacy` folder and any folder that is not in `PRESET_NAMES` are ignored.
- No `build.rs`, no hash and no clock comparison.
- Cargo runs with `-j4` per crate, never `--workspace` or `--all`.
- Tests use `.expect("...")` and `expect_err`, never the unwrap call.
- No new file in `crates/` outside `tests/`.

## Review Focus

1. A refused refresh writes nothing, not even the manifest. Pinned by `a_stale_build_refuses_and_writes_nothing`.
2. `--force` alone does not pass a stale build. Pinned by `force_does_not_allow_a_stale_build`.
3. A source folder that is gone skips the check. Pinned by `a_missing_source_folder_is_not_stale` and `a_missing_source_folder_refreshes_as_before`.
4. An agent file added in the checkout but not built in counts as stale. Pinned by `a_source_file_that_is_not_embedded_is_stale`.
5. A file in `legacy/` never counts. Pinned by `the_legacy_folder_is_ignored`.

## File Structure

- `crates/factory-core/src/preset.rs`: `build_source_dir`, `stale_files` and their unit tests.
- `crates/factory-cli/src/cli.rs`: the `--allow-stale` flag.
- `crates/factory-cli/src/presets.rs`: `refresh_from` and the refusal.
- `crates/factory-cli/tests/presets_refresh.rs`: the integration tests.
- `docs/reference/projects-and-supervisor.md`: one paragraph.

### Task 1: The stale check in factory-core

**Files:**
- Modify: `crates/factory-core/src/preset.rs`

**Interfaces:**
- Consumes: `PRESET_NAMES`, `embedded(name)`, `files_of(presets_dir, preset)` (it gives each file's relative name, such as `rust/agents/factory-builder.md`) and `seed(presets_dir)`.
- Produces:
  - `pub fn build_source_dir() -> PathBuf`: `Path::new(env!("CARGO_MANIFEST_DIR")).join("presets")`.
  - `pub fn stale_files(source: &Path) -> Vec<String>`: the sorted relative names of the files that differ between the embedded text and `source`. It is empty when `source` is not a directory.

- [ ] **Step 1: Read.** Read `files_of`, `seed` and the tests module in `crates/factory-core/src/preset.rs`.

- [ ] **Step 2: Write the failing tests** in the tests module. Build a matching source with `seed` into `tempfile::tempdir()`, as the existing tests there do. One full example:

```rust
#[test]
fn a_changed_source_file_is_stale() {
    let dir = tempfile::tempdir().expect("tmp");
    seed(dir.path()).expect("seed");
    std::fs::write(dir.path().join("rust/config.toml"), "# newer\n").expect("edit");
    assert_eq!(stale_files(dir.path()), vec!["rust/config.toml".to_string()]);
}
```

The others:

| Test | Setup after `seed` | Expected |
|---|---|---|
| `a_source_that_matches_the_build_is_not_stale` | nothing | `stale_files` is empty |
| `a_source_file_that_is_not_embedded_is_stale` | write `rust/agents/extra.md` | `["rust/agents/extra.md"]` |
| `an_embedded_file_missing_from_the_source_is_stale` | remove `go/agents/factory-kb-refresher.md` | `["go/agents/factory-kb-refresher.md"]` |
| `a_missing_source_folder_is_not_stale` | call with `dir.path().join("nope")` | empty |
| `the_legacy_folder_is_ignored` | write `legacy/old.md` and `legacy/agents/old.md` | empty |
| `the_checked_in_presets_match_the_build` | call `stale_files(&build_source_dir())` | empty |

- [ ] **Step 3: Run them and expect failure.** Run `cargo test -j4 -p factory-core preset`. Expected: `cannot find function 'stale_files' in this scope`.

- [ ] **Step 4: Implement** `build_source_dir` and `stale_files` in `preset.rs`. For each name in `PRESET_NAMES`, compare each embedded file's text with the file `source.join(rel)` (stale when the text differs or the file is absent), then list `*.md` under `source/<name>/agents/` and `source/<name>/config.toml` and add every one that is not an embedded relative name. Return a sorted, de-duplicated list.

- [ ] **Step 5: Run the tests and expect them to pass.** Run `cargo test -j4 -p factory-core preset`. Expected: all pass, including the 7 new tests.

### Task 2: Refuse in the command

**Files:**
- Modify: `crates/factory-cli/src/cli.rs`, `crates/factory-cli/src/presets.rs`, `docs/reference/projects-and-supervisor.md`
- Test: `crates/factory-cli/tests/presets_refresh.rs`

**Interfaces:**
- Consumes: `preset::stale_files`, `preset::build_source_dir`, `preset::seed`, `preset::refresh`, `CliError::Refused(String)`.
- Produces:
  - `PresetsCmd::Refresh { force: bool, allow_stale: bool }`, with `#[arg(long)]` on `allow_stale` and the help text `Refresh even when this build is older than the presets in its source checkout.`
  - `pub fn refresh_from(home: &Home, force: bool, allow_stale: bool, source: &Path) -> Result<String, CliError>` in `presets.rs`. The existing `refresh` calls it with `&preset::build_source_dir()`.
  - The refusal text: `this build is older than the presets in <source> (<n> files differ, first: <name>); run cargo build -j4 -p factory-cli, or pass --allow-stale`.

- [ ] **Step 1: Read.** Read `crates/factory-cli/src/presets.rs`, the `PresetsCmd` enum in `cli.rs` and `crates/factory-cli/tests/presets_refresh.rs`.

- [ ] **Step 2: Write the failing tests** in `presets_refresh.rs`. Build the matching source with `preset::seed` into a temporary folder and the home as `the_command_reports_each_outcome_and_refused_paths` does. One full example:

```rust
#[test]
fn a_stale_build_refuses_and_writes_nothing() {
    let tmp = tempfile::tempdir().expect("tmp");
    let home = Home::at(tmp.path().join("home"));
    let source = tmp.path().join("src");
    preset::seed(&source).expect("seed");
    std::fs::write(source.join("rust/config.toml"), "# newer\n").expect("edit");
    let err = presets::refresh_from(&home, false, false, &source).expect_err("stale");
    let text = err.to_string();
    assert!(text.contains("this build is older"), "{text}");
    assert!(text.contains("--allow-stale"), "{text}");
    assert!(text.contains("rust/config.toml"), "{text}");
    assert!(!home.presets_dir().exists(), "nothing is written");
}
```

The others:

| Test | Call | Expected |
|---|---|---|
| `allow_stale_refreshes_anyway` | stale source, `refresh_from(&home, false, true, &source)` | `Ok`, the home presets folder exists |
| `force_does_not_allow_a_stale_build` | stale source, `refresh_from(&home, true, false, &source)` | `expect_err`, message holds `this build is older` |
| `a_missing_source_folder_refreshes_as_before` | `refresh_from(&home, false, false, &tmp.path().join("nope"))` | `Ok`, the home presets folder exists |

- [ ] **Step 3: Run them and expect failure.** Run `cargo test -j4 -p factory-cli --test presets_refresh`. Expected: `cannot find function 'refresh_from' in module 'presets'`.

- [ ] **Step 4: Implement** the flag, `refresh_from` and the refusal. Check `stale_files(source)` first and return `CliError::Refused` before the home is touched; pass `allow_stale` through `presets::run` from the `Refresh` match arm. Keep the existing output lines unchanged.

- [ ] **Step 5: Add the docs paragraph** under `factory presets refresh` in `docs/reference/projects-and-supervisor.md`: the refusal and its message, the `--allow-stale` flag, that `--force` does not imply it, and that a missing source folder skips the check.

- [ ] **Step 6: Run the tests and expect them to pass.** Run `cargo test -j4 -p factory-cli --test presets_refresh`. Expected: the existing test and the 4 new ones pass.

Next plan: none
