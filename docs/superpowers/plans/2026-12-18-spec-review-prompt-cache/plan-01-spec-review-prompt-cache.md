# Spec Review Prompt Cache Implementation Plan

> **Spec:** docs/superpowers/specs/2026-12-18-spec-review-prompt-cache-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A saved spec review is reused only when the driver-built reviewer prompt text is the same.

**Commit:** fix(spec): key saved reviews on the driver prompt

**Architecture:** The fixed base prompt text becomes a constant in `specs.rs`, filled in with the paths at build time. `spec_check.rs` hashes that constant and the three intake lines, for every spec, into `review_key`. Saved reviews under the old key are simply not found.

**Tech Stack:** Rust, `sha2` (already used by `review_key`), the existing `spec_review.rs` integration fixtures. The logic sits behind the `AgentRunner` port in tests (`ScriptedRunner`).

## Global Constraints

- The finished base prompt stays byte for byte what it is today.
- The key stays 64 hex characters and never contains a folder or a path.
- Cargo runs with `-j4` per crate, never `--workspace` or `--all`.
- Tests use `.expect("...")` and `expect_err`, never the unwrap call.
- No new file in `crates/` outside `tests/`.

## Review Focus

1. The same spec in another folder keeps its key. Pinned by `the_key_does_not_depend_on_the_folder`.
2. An intake line edit changes every key, normal specs included. Pinned by `a_changed_intake_line_changes_the_key`.
5. A spec or plan path that contains `{cwd}` or `{plans}` leaves the finished prompt as it is today. Pinned by `a_path_holding_a_placeholder_is_not_filled_again`.
3. A review saved under the legacy key is not reused. Pinned by `a_review_saved_under_the_legacy_key_is_not_reused`.
4. Text moved between two prompt parts changes the key. Pinned by `text_moved_between_prompt_parts_is_a_different_key`.

## File Structure

- `crates/factory-engine/src/specs.rs`: `SPEC_REVIEW_PROMPT`, `fill_prompt` and `spec_reviewer_agent` using them, plus the golden test and the placeholder test.
- `crates/factory-engine/src/spec_check.rs`: `prompt_parts`, the new `review_key` argument, the call site and unit tests.
- `crates/factory-engine/tests/spec_review.rs`: the integration tests.
- `docs/reference/software-factory.md`: one sentence.

### Task 1: Move the base prompt into a constant

**Files:**
- Modify: `crates/factory-engine/src/specs.rs`

**Interfaces:**
- Consumes: `spec_reviewer_agent(repo, config, cwd, spec, plans) -> AgentSpec` (`specs.rs:787`).
- Produces: `pub(crate) const SPEC_REVIEW_PROMPT: &str`, the text of today's prompt with the placeholders `{spec}`, `{plans}` and `{cwd}`. `fn fill_prompt(template: &str, spec: &str, plans: &str, cwd: &str) -> String` fills the three placeholders in one pass over the template, and inserted text is never scanned again. `spec_reviewer_agent` builds its prompt with it, so the finished text is unchanged.

- [ ] **Step 1: Read.** Read `spec_reviewer_agent` in `crates/factory-engine/src/specs.rs`.

- [ ] **Step 2: Write the golden test** `the_base_prompt_text_is_unchanged` in the tests module of `specs.rs`. It builds the agent with `Config::default()`, a repo opened as the existing tests in that module do, `cwd` `/c`, spec `/s/design.md` and plans `/p/a.md`, `/p/b.md`, and compares `agent.prompt` with a `GOLDEN` constant that starts empty:

```rust
const GOLDEN: &str = "";
assert_eq!(agent.prompt, GOLDEN);
```

- [ ] **Step 3: Run it on the unchanged code and expect it to fail.** Run `cargo test -j4 -p factory-engine the_base_prompt_text_is_unchanged`. Expected: the failure prints the actual prompt. Paste it into `GOLDEN`, run again, and expect it to pass on the unchanged code.

- [ ] **Step 4: Implement** `SPEC_REVIEW_PROMPT` and `fill_prompt`, and change `spec_reviewer_agent` to use it. Walk the template once and copy any inserted value as it is; do not call `str::replace` three times. Keep the text exactly as it was.

Add the test `a_path_holding_a_placeholder_is_not_filled_again` next to the golden test. It calls `fill_prompt("{spec} {plans} {cwd}", "{cwd}", "{plans}", "/c")` and expects exactly `"{cwd} {plans} /c"`. Write it before the implementation; it fails with `cannot find function 'fill_prompt'`.

- [ ] **Step 5: Run the tests and expect them to pass.** Run `cargo test -j4 -p factory-engine specs`. Expected: all pass, including the golden test.

### Task 2: Hash the prompt parts into the review key

**Files:**
- Modify: `crates/factory-engine/src/spec_check.rs`, `docs/reference/software-factory.md`
- Test: `crates/factory-engine/src/spec_check.rs` (unit tests), `crates/factory-engine/tests/spec_review.rs`

**Interfaces:**
- Consumes: `SPEC_REVIEW_PROMPT` (added by the previous task), `INTAKE_PROMPT_LINE`, `INTAKE_PROMPT_QUOTES`, `NO_DECISIONS_LINE`, and the existing `review_key`.
- Produces:
  - `fn prompt_parts() -> Vec<&'static str>`: always `[SPEC_REVIEW_PROMPT, INTAKE_PROMPT_LINE, INTAKE_PROMPT_QUOTES, NO_DECISIONS_LINE]`.
  - `fn review_key(spec: &str, plans: &[String], agent: &str, intake: bool, prompt: &[&str]) -> String`. After the agent file, each prompt part is added with the same 8 byte little-endian length prefix as the other parts. The call site passes `&prompt_parts()`.

- [ ] **Step 1: Read.** Read `review_key`, the call site (around line 555), the constants and `reviewer_prompt` in `crates/factory-engine/src/spec_check.rs`, the test `the_review_key_changes_with_a_plan`, and the tests `an_approved_spec_is_not_reviewed_twice` and `a_changed_plan_is_reviewed_again` in `crates/factory-engine/tests/spec_review.rs`.

- [ ] **Step 2: Write the failing unit tests** next to `the_review_key_changes_with_a_plan`, and add the new argument `&[]` to the calls in that existing test. One full example:

```rust
#[test]
fn a_changed_base_prompt_changes_the_key() {
    let a = review_key("spec", &["p".into()], "agent", false, &["base"]);
    assert_ne!(a, review_key("spec", &["p".into()], "agent", false, &["base 2"]));
    assert_eq!(a, review_key("spec", &["p".into()], "agent", false, &["base"]));
    assert_eq!(a.len(), 64);
}
```

The others:

| Test | Inputs | Expected |
|---|---|---|
| `a_changed_intake_line_changes_the_key` | intake false, parts `["b", "x"]` against `["b", "y"]` | different keys |
| `text_moved_between_prompt_parts_is_a_different_key` | parts `["ab", "c"]` against `["a", "bc"]` | different keys |
| `the_prompt_parts_are_the_base_template_and_the_three_intake_lines` | `prompt_parts()` | the four constants in order |
| `the_key_does_not_depend_on_the_folder` | `prompt_parts()[0]` holds the literal placeholders `{spec}`, `{plans}` and `{cwd}`, so no path is hashed | all three present |

- [ ] **Step 3: Write the failing integration test** in `crates/factory-engine/tests/spec_review.rs`:

```rust
#[test]
fn a_review_saved_under_the_legacy_key_is_not_reused() {
    let fx = fixture(vec![reviewer(APPROVE)], Config::default());
    let legacy = legacy_key(SPEC, &[PLAN]);
    let dir = fx.driver.layout().spec_reviews_dir();
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join(format!("{legacy}.md")), APPROVE).expect("saved");
    new(&fx, None).expect("job");
    assert_eq!(fx.runner.specs_for("spec-reviewer").len(), 1);
}
```

`legacy_key(spec, plans)` is a helper in the test file that recomputes today's hash with `sha2::Sha256`: the intake byte `0`, then the spec, each plan and the empty agent file text, each with an 8 byte little-endian length prefix, as lowercase hex. The fixture has no resolved agent files, so the agent text is empty.

- [ ] **Step 4: Run the tests and expect them to fail.** Run `cargo test -j4 -p factory-engine spec_check` and `cargo test -j4 -p factory-engine --test spec_review legacy`. Expected: `this function takes 4 arguments but 5 arguments were supplied` and `cannot find function 'prompt_parts'`; once the signature compiles, the integration test fails with `left: 0, right: 1` until the key changes.

- [ ] **Step 5: Implement** `prompt_parts`, the new `review_key` argument and the call site. Add one sentence to the spec review paragraph of `docs/reference/software-factory.md`: the key also covers the driver-built prompt text, so the first review after an upgrade of those lines runs again.

- [ ] **Step 6: Run the tests and expect them to pass.** Run `cargo test -j4 -p factory-engine`. Expected: all pass, including the 5 new unit tests, the integration test and the existing `an_approved_spec_is_not_reviewed_twice`. Then run `cargo fmt` and `cargo clippy -j4 -p factory-engine -- -D warnings`.

Next plan: none
