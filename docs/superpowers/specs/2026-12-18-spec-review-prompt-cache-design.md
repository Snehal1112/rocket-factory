# Key saved spec reviews on the driver's prompt text

**Commit:** fix(spec): key saved reviews on the driver prompt

## Goal

A saved spec review is reused only when the reviewer would get the same prompt, including the prompt text that the driver itself builds.

## Overview

The spec review is saved per key, and a saved `VERDICT: APPROVE` is reused without running the reviewer again. The key already covers the spec, each plan, the reviewer's agent file and the intake flag. It does not cover the prompt text that the driver builds in Rust: the base prompt and the three intake lines. Job 136 added or changed those lines. A spec approved before that change can still be reused and skip the new rules. Issue #176.

The ticket says the key has no prompt marker at all. That is only partly true: a change to the preset's agent file already gives a new key. The gap is the text in the binary.

## Current state

| Part | Behaviour today | Where |
|---|---|---|
| Key | SHA-256 over an intake byte, the spec, each plan and the agent file, each with an 8 byte length prefix | `crates/factory-engine/src/spec_check.rs:83-97` |
| Key call | `review_key(&spec_text, &plan_texts, reviewer_file_text(driver), intake_tree.is_some())` | `crates/factory-engine/src/spec_check.rs:555-560` |
| Reuse | a saved review whose last line is `VERDICT: APPROVE` is returned without a run | `crates/factory-engine/src/spec_check.rs:580` |
| Base prompt | built with `format!`, with the spec path, plan paths and checkout path inside the text | `crates/factory-engine/src/specs.rs:795-803` |
| Intake lines | `INTAKE_PROMPT_LINE`, `INTAKE_PROMPT_QUOTES`, `NO_DECISIONS_LINE`, added by `reviewer_prompt` | `crates/factory-engine/src/spec_check.rs:282-306` |
| Existing key test | `the_review_key_changes_with_a_plan` | `crates/factory-engine/src/spec_check.rs:1103` |
| Docs | the spec review paragraph | `docs/reference/software-factory.md:38` |

Gap: editing any driver-built prompt text leaves the key the same, so an old approval is reused.

## Non-goals

- The reviewer model and the agent CLI stay out of the key.
- A manual `PROMPT_VERSION` constant. The text itself is hashed, so nothing is bumped by hand.
- Any change to the review itself, to `VERDICT` parsing or to what the reviewer is asked.

## Design

### Flow

```
review key = SHA-256( intake byte,
                      spec, each plan, agent file,
                      driver prompt parts )      <- new
driver prompt parts = [ base template, INTAKE_PROMPT_LINE, INTAKE_PROMPT_QUOTES, NO_DECISIONS_LINE ]   (for every spec)
```

### 1. One constant for the base prompt text

The base prompt in `spec_reviewer_agent` moves into a constant with placeholders for the three paths, and the function fills them in:

```rust
/// The fixed text of the spec reviewer's base prompt. The placeholders are `{spec}`, `{plans}` and `{cwd}`.
pub(crate) const SPEC_REVIEW_PROMPT: &str = "...";
```

The finished prompt is word for word what it is today. The function fills the placeholders in one pass over the template, so a path that itself contains `{cwd}` or `{plans}` is copied as it is and never filled again. The key hashes the constant, never the finished text, so a different folder or spec path does not change the key.

### 2. The prompt parts that the key hashes

```rust
/// The driver-built prompt text that a saved review depends on.
fn prompt_parts() -> Vec<&'static str>
```

It always returns `[SPEC_REVIEW_PROMPT, INTAKE_PROMPT_LINE, INTAKE_PROMPT_QUOTES, NO_DECISIONS_LINE]`, whether the spec is an intake spec or not. A change to any of the four therefore changes every key.

### 3. The key

```rust
fn review_key(spec: &str, plans: &[String], agent: &str, intake: bool, prompt: &[&str]) -> String
```

After the agent file, each prompt part is added with the same 8 byte length prefix as the other parts. The call site passes `&prompt_parts()`.

Example: an edit to `NO_DECISIONS_LINE` gives a different key for every spec, intake or not.

### 4. Effect on saved reviews

Every review saved before this change has the old key, so the first `factory new` after the upgrade runs the reviewer once for a spec that is built again. This is accepted and documented in one sentence in `docs/reference/software-factory.md`.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| Base template text edited | new key for every spec, one fresh review |
| An intake line edited | new key for every spec, one fresh review |
| Same spec in another folder | same key, because paths are not hashed |
| A review saved under the old key | not found, the reviewer runs, the new result is saved under the new key |
| `reuse_saved` set | still reuses any review saved under the current key, whatever its verdict |
| Text moved between two prompt parts | different key, because of the length prefixes |

## Testing

In `crates/factory-engine/src/spec_check.rs` (unit tests next to `the_review_key_changes_with_a_plan`, which gains the new argument):

- `a_changed_base_prompt_changes_the_key`
- `a_changed_intake_line_changes_the_key`
- `text_moved_between_prompt_parts_is_a_different_key`
- `the_prompt_parts_are_the_base_template_and_the_three_intake_lines`
- `a_review_saved_under_an_old_key_is_not_reused` (the saved file sits under a key made without the prompt parts, and the reviewer runs again; build it as the existing saved-review tests in this file do)

In `crates/factory-engine/src/specs.rs`:

- `the_base_prompt_text_is_unchanged` (a golden test: the prompt built for fixed paths equals today's text, written out as a constant in the test)
- `a_path_holding_a_placeholder_is_not_filled_again` (in `specs.rs`: `fill_prompt` copies a value that contains `{cwd}` as it is)

Commands: `cargo test -j4 -p factory-engine spec_check`, `cargo test -j4 -p factory-engine specs`, then `cargo test -j4 -p factory-engine`, `cargo fmt` and `cargo clippy -j4 -p factory-engine`.

## Files changed

- `crates/factory-engine/src/spec_check.rs`: `prompt_parts`, `review_key`, the call site and the tests.
- `crates/factory-engine/src/specs.rs`: `SPEC_REVIEW_PROMPT` and the golden test.
- `docs/reference/software-factory.md`: one sentence.

## Constraints

- The finished base prompt stays exactly the same.
- The key stays 64 hex characters and stays independent of folders and paths.
- No change to the saved review file format or folder.
- Cargo runs with `-j4`, per crate.
- `crates/factory-engine/src/spec_check.rs` and `specs.rs` are in `risk_paths` (`.factory/override.toml`), so the job will park for the user's approval.

## Acceptance criteria

- A spec or plan path that contains `{cwd}` or `{plans}` does not change the finished prompt.
- Changing the base prompt text changes the key of every spec.
- Changing an intake line changes the key of every spec, intake or not.
- The key is the same for the same spec in another folder.
- A review saved under the old key is not reused: the reviewer runs once and the result is saved under the new key.
- The finished base prompt text is byte for byte as before (golden test).
- The docs say the first review after the upgrade runs again.

## Out of scope

- The reviewer model and the agent CLI in the key.
- A hand-bumped prompt version.
- Pruning old saved reviews.

## Decisions

- How does the key notice a driver prompt change? Options: hash the driver-built prompt parts into the key, a `PROMPT_VERSION` constant bumped by hand, both. Chosen: hash the parts, so nothing can be forgotten. Decided by: user
- Does the key include the reviewer model? Options: no, keep the fix to the prompt; yes, the model name; the model and the agent CLI. Chosen: no. Decided by: user
- Do the intake lines change normal-spec keys? Options: no, only intake keys; yes, all keys. Chosen: yes, all keys, so any wording edit of a driver prompt line re-reviews every spec. Decided by: user
- Is the base prompt hashed as finished text or as its template? Options: template with placeholders, finished text. Chosen: the template, so folders and paths do not change the key. Decided by: user
