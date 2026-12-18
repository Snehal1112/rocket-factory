# Refuse a preset refresh from a stale build

## Goal

`factory presets refresh` refuses to copy preset text from a build that is older than the presets in the checkout it was built from, and tells the user how to fix it.

## Overview

The preset text is compiled into the binary with `include_str!`, and `factory presets refresh` copies that text into the factory home. The installed `factory` is a link to `target/debug/factory`, which nobody rebuilds after a job merges. On 2026-12-14 the build was 10 minutes older than the merge of job 136, so a refresh would have copied the old drafter text into `~/.factory/presets/` and said nothing. The copy overwrites good text with old text, and the next intake or spec review runs with the old rules. Issue #179.

## Current state

| Part | Behaviour today | Where |
|---|---|---|
| Embedded text | six presets, each a `config.toml` and a list of agent files, built with `include_str!` | `crates/factory-core/src/preset.rs:20-200` |
| Preset names | `PRESET_NAMES`: rust, go, ruby, csharp, node, python (the `legacy` folder in the source is not one of them) | `crates/factory-core/src/preset.rs:12` |
| File list | `files_of(presets_dir, preset)` gives path, text, agent name and relative name per file | `crates/factory-core/src/preset.rs:251` |
| Refresh | `preset::refresh(presets_dir, force)` writes the embedded text and the manifest | `crates/factory-core/src/preset.rs:328` |
| Command | `presets::refresh(home, force)` calls it and prints the report | `crates/factory-cli/src/presets.rs:15` |
| Flags | `Refresh { force }` only | `crates/factory-cli/src/cli.rs:360` |
| Tests | refresh tests live in `crates/factory-cli/tests/presets_refresh.rs` | same file |
| Docs | the command is described in `docs/reference/projects-and-supervisor.md:148` | same file |
| Build stamp | none: the binary does not know which source it was built from | `crates/factory-cli/` has no `build.rs` |

The gap: nothing compares the text in the binary with the text in the source it came from.

## Non-goals

- No warning in `factory status`, and no check in `factory upgrade` (it also refreshes presets and keeps today's behaviour; see Follow-ups).
- No `build.rs`, no commit stamp, no clock or file-time comparison.
- No automatic rebuild.

## Design

```
presets refresh
  -> source = <CARGO_MANIFEST_DIR of factory-core at build time>/presets
  -> stale  = embedded files that differ from the source files, or source files that are not embedded
  -> stale and no --allow-stale : print one error, write nothing, exit non-zero
  -> otherwise                  : refresh as today
```

### 1. The source folder

`factory-core` bakes its own manifest folder into the binary with `env!("CARGO_MANIFEST_DIR")`. The source presets are at `<that>/presets`.

```rust
/// The presets folder of the checkout this build came from.
pub fn build_source_dir() -> PathBuf
```

### 2. The stale check

```rust
/// Names, relative to the presets folder, of the files that differ between the text in
/// the binary and the files under `source`. Empty when `source` does not exist.
pub fn stale_files(source: &Path) -> Vec<String>
```

For each name in `PRESET_NAMES`, each embedded file (the relative names `files_of` gives, such as `rust/config.toml` and `rust/agents/factory-builder.md`) is compared by exact text with the file of the same relative name under `source`. A file counts as stale when the text differs or the source file is missing. Every `config.toml` and every `*.md` under `source/<name>/agents/` that is not embedded also counts as stale. The `legacy` folder and any other folder are ignored. The list is sorted. A source folder that does not exist makes the check pass: it never blocks on the machine.

Example: the builder agent file changed in the checkout after the build gives `["rust/agents/factory-builder.md"]` and, if the same text sits in other presets, those too.

### 3. The command

`PresetsCmd::Refresh` gains `--allow-stale` (a bool flag, off by default). Help text: `Refresh even when this build is older than the presets in its source checkout.`

`presets::refresh(home, force, allow_stale)` calls an inner function `refresh_from(home, force, allow_stale, source: &Path)` with `build_source_dir()`. The inner function takes the source folder so tests can use a temporary folder. When `stale_files(source)` is not empty and `allow_stale` is false, it returns an error before it touches the home:

```
this build is older than the presets in <source> (<n> files differ, first: <name>); run cargo build -j4 -p factory-cli, or pass --allow-stale
```

`--force` does not imply `--allow-stale`: `--force` is about files edited by hand in the home, `--allow-stale` is about the build.

### 4. Docs

`docs/reference/projects-and-supervisor.md` gets one paragraph under the `factory presets refresh` description: the refusal, the message, the flag, and that a missing source folder skips the check.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| Build matches the source | the check passes, refresh as today |
| A preset file changed in the checkout after the build | refused, names the count and the first file |
| A new agent file added in the checkout, not built in | refused |
| An agent file removed in the checkout | refused (an embedded file has no source file) |
| The checkout has uncommitted edits to a preset | refused until rebuilt, which is correct: the build is older than the source |
| The source folder does not exist (a binary on another machine, a deleted worktree) | check skipped, refresh as today |
| `--allow-stale` | check skipped, refresh as today |
| A file only in `legacy/` | ignored |
| `--force` without `--allow-stale` on a stale build | refused |
| The refusal | nothing is written, not even the manifest |

## Testing

In `crates/factory-core/src/preset.rs` (unit tests, with a temporary folder filled from the embedded text):

- `a_source_that_matches_the_build_is_not_stale`
- `a_changed_source_file_is_stale`
- `a_source_file_that_is_not_embedded_is_stale`
- `an_embedded_file_missing_from_the_source_is_stale`
- `a_missing_source_folder_is_not_stale`
- `the_legacy_folder_is_ignored`
- `the_checked_in_presets_match_the_build` (calls `stale_files(&build_source_dir())` and expects an empty list, so a change to a preset file and a stale test binary cannot pass together)

In `crates/factory-cli/tests/presets_refresh.rs`:

- `a_stale_build_refuses_and_writes_nothing` (a temporary source with one changed file; the error holds `this build is older`, `--allow-stale` and the file name; the home presets folder has no new file)
- `allow_stale_refreshes_anyway`
- `force_does_not_allow_a_stale_build`
- `a_missing_source_folder_refreshes_as_before`

Commands: `cargo test -j4 -p factory-core preset`, `cargo test -j4 -p factory-cli --test presets_refresh`.

## Files changed

- `crates/factory-core/src/preset.rs`: `build_source_dir`, `stale_files`, unit tests.
- `crates/factory-cli/src/cli.rs`: the `--allow-stale` flag.
- `crates/factory-cli/src/presets.rs`: `refresh_from` and the refusal.
- `crates/factory-cli/tests/presets_refresh.rs`: the integration tests.
- `docs/reference/projects-and-supervisor.md`: one paragraph.

## Constraints

- `preset.rs` and `crates/factory-core/presets/**` are risk paths (`.factory/override.toml`), so the job parks for `factory approve <id>`.
- The check only reads files. It never writes, and never runs `git`.
- Cargo runs with `-j4` per crate, never `--workspace` or `--all`.
- A new file in `crates/` outside `tests/` must be classified; this spec adds none.

## Acceptance criteria

- `factory presets refresh` on a build that matches its source refreshes as before.
- On a build whose source presets differ, it exits non-zero, writes nothing, and the message names the source folder, the number of files and the first file.
- `--allow-stale` refreshes anyway, and `--force` alone does not.
- A source file that is not embedded, and an embedded file with no source file, both count as stale.
- A missing source folder skips the check.
- The `legacy` folder is ignored.
- `docs/reference/projects-and-supervisor.md` describes the refusal and the flag.

## Out of scope

- Any check outside `factory presets refresh`.
- Stamping a commit or a hash into the binary.

## Follow-ups

- Make `factory upgrade` use the same stale check before it refreshes presets.
- Warn about a stale build in `factory status`.

## Decisions

- How is a stale build detected? Options: a hash of the preset text stamped into the binary; the file time of the binary against the last preset commit; a commit stamp compared with the tip. Chosen: compare the preset text in the binary with the preset text of its source checkout. Decided by: user
- Which source folder is compared? Options: the checkout the binary was built from; the registered project's checkout; a `--source` flag. Chosen: the checkout the binary was built from, skipped silently when it is gone. Decided by: user
- What happens on a stale build? Options: refuse and name the fix, with `--allow-stale` to pass; warn and continue; ask in a terminal. Chosen: refuse and name the fix. Decided by: user
- Which commands check? Options: `presets refresh` only; also `factory upgrade`; also `factory status`. Chosen: `presets refresh` only. Decided by: user
- Is the text compared directly or through a stamped hash? Options: direct text comparison against the source files; a hash computed by a build script. Chosen: direct comparison, which needs no build script and gives the same answer as a hash of the same text. Decided by: call
