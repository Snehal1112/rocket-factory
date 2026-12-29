# Security review on the normal model for size-only diffs

> **Spec:** docs/superpowers/specs/2026-12-29-security-review-model-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A large diff that is not risky runs the security review on `reviewer_model`, unless `security_large_on_size` is true.

**Commit:** feat(review): keep security on the normal model

**Architecture:** A new boolean `Config` key says whether size alone gives the security reviewer the large model. `review_stage_as` already picks one model; it now derives a second one for the security role and records it in the ledger when the two differ.

**Tech Stack:** Rust (`factory-core`, `factory-engine`), the `AgentRunner` port with the scripted runner fake.

## Global Constraints

- `security_large_on_size` is a boolean in `Config` with the default `false`.
- A risky diff gives both roles the large model. A job model wins for both roles.
- The code reviewer's model and the existing `review model:` ledger line do not change.
- The new ledger line is exactly `Ruling: security review model: <model> (size only, security_large_on_size is off)`.
- When the security review runs or is skipped does not change.
- `cargo test -j4 -p <crate>` per crate. Never `--workspace`, `--all` or `CARGO_TARGET_DIR`.
- No unwrap in production code. Tests use `.expect("...")` and `expect_err`.
- Comments are short full sentences that end with a period. No emojis.

## Review Focus

1. A diff that is both risky and over the threshold. The user expects the large model for both. Pinned by `a_risky_diff_gives_both_reviewers_the_large_model`.
2. A project with no `reviewer_model_large`. The user expects one model and no new ledger line. Pinned by `with_no_large_model_there_is_no_security_line`.
3. A large docs-only diff, where the security review is skipped. The user expects no line about a review that did not run. Pinned by `a_skipped_security_review_writes_no_model_line`.
4. A value such as `"yes"` in `project.toml`. The user expects a config error. Pinned by `security_large_on_size_defaults_off_and_parses`.
5. A job started with `--opus`. The user expects Opus for both roles. Pinned by `a_job_model_wins_for_both_reviewers`.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-core/src/config.rs` | the key, its default and its test |
| `crates/factory-core/src/settings_block.rs` | the key in the listed settings |
| `docs/reference/project-toml-reference.md` | the setting's row |
| `crates/factory-engine/src/review.rs` | the security model and the ledger line |
| `crates/factory-engine/tests/multi_review.rs` | the behaviour tests |
| `docs/reference/software-factory.md` | the reviewer model text |

---

### Task 1: The setting

**Files:**
- Modify: `crates/factory-core/src/config.rs`, `crates/factory-core/src/settings_block.rs`, `docs/reference/project-toml-reference.md`
- Test: the `tests` module of `crates/factory-core/src/config.rs`

**Interfaces:**
- Produces: `pub security_large_on_size: bool` on `factory_core::Config`, default `false`.

- [ ] **Step 1: Read** the spec section Design 1, the field and default of `cargo_lock_check` in `config.rs`, the test `cargo_lock_check_defaults_on_and_parses`, the `reviewer_large_over_lines` entry and the test `every_config_key_is_listed_once` in `settings_block.rs`, and line 75 of `docs/reference/project-toml-reference.md`.
- [ ] **Step 2: Write the failing test** next to `cargo_lock_check_defaults_on_and_parses`:

```rust
#[test]
fn security_large_on_size_defaults_off_and_parses() {
    assert!(!Config::default().security_large_on_size);
    let on = Config::parse("security_large_on_size = true").expect("parses");
    assert!(on.security_large_on_size);
    Config::parse("security_large_on_size = \"yes\"").expect_err("not a bool");
}
```

- [ ] **Step 3: Run** `cargo test -j4 -p factory-core security_large_on_size`. Expected: FAIL to compile with `no field `security_large_on_size``.
- [ ] **Step 4: Add the field** after `reviewer_large_over_lines` with a one-line doc comment: whether a diff that is only large gives the security reviewer the large model. Default `false`.
- [ ] **Step 5: Add `("security_large_on_size", None)`** to the settings block after `reviewer_large_over_lines`.
- [ ] **Step 6: Run** `cargo test -j4 -p factory-core`. Expected: PASS, `every_config_key_is_listed_once` included.
- [ ] **Step 7: Add one row** to `docs/reference/project-toml-reference.md` after `reviewer_large_over_lines`: key `security_large_on_size`, type boolean, default `false`, with the text: when false, a diff that is large but not risky runs the security review on `reviewer_model`; when true, the security reviewer gets the same model as the code reviewer. A risky diff and a job's `--model` are not affected.
- [ ] **Step 8: Run** `cargo fmt -p factory-core`.

### Task 2: The security reviewer's model

**Files:**
- Modify: `crates/factory-engine/src/review.rs`, `docs/reference/software-factory.md`
- Test: `crates/factory-engine/tests/multi_review.rs`

**Interfaces:**
- Consumes: `Config::security_large_on_size: bool`, `Engine::reviewer_model_for(changed_lines: usize, risky: bool) -> &str`, `Engine::security_spec_with_model(cwd, diff, names, round, extra, model)`.
- Port: the logic sits behind `AgentRunner`; tests read the model from the `AgentSpec` the scripted runner received.

- [ ] **Step 1: Read** the spec sections Design 2 and 3 and the edge case table, `review_stage_as` in `review.rs`, the helpers `reviewed_fixture_with`, `scripted_roles`, `engine` and `reply` in `multi_review.rs`, and `set_job_model` in `tests/job_model.rs`.
- [ ] **Step 2: Write the failing tests** in `multi_review.rs`:

```rust
fn model_fixture(over: u32, files: &[&'static str], on_size: bool) -> Fixture {
    let mut fx = Fixture::new();
    fx.config.reviewer_model = "sonnet".into();
    fx.config.reviewer_model_large = Some("opus".into());
    fx.config.reviewer_large_over_lines = over;
    fx.config.security_large_on_size = on_size;
    reviewed_fixture_with(fx, &["code", "security"], files)
}

/// Runs the review and returns the code model, the security model and the ledger.
fn review_models(fx: &Fixture) -> (Option<String>, Option<String>, String) {
    let runner = scripted_roles(vec![
        ("reviewer", reply(CODE_OK)),
        ("security-review", reply(SECURITY_OK)),
    ]);
    engine(fx, &runner).review_stage().expect("review");
    let model = |role: &str| runner.specs_for(role).pop().and_then(|s| s.model);
    let ledger = std::fs::read_to_string(fx.job_dir.join("progress.md")).expect("ledger");
    (model("reviewer"), model("security-review"), ledger)
}

#[test]
fn a_large_safe_diff_reviews_security_on_the_normal_model() {
    let fx = model_fixture(1, &["a.txt", "b.txt"], false);
    let (code, security, ledger) = review_models(&fx);
    assert_eq!(code.as_deref(), Some("opus"));
    assert_eq!(security.as_deref(), Some("sonnet"));
    assert!(
        ledger.contains(
            "Ruling: security review model: sonnet (size only, security_large_on_size is off)"
        ),
        "{ledger}"
    );
}
```

  The other tests use the same two helpers:

| Name | Fixture | Assertions |
|---|---|---|
| `security_large_on_size_keeps_the_large_model` | `model_fixture(1, &["a.txt", "b.txt"], true)` | both `opus`, the ledger has no `security review model:` |
| `a_risky_diff_gives_both_reviewers_the_large_model` | `model_fixture(1, &["src-tauri/src/lib.rs", "a.txt"], false)` | both `opus`, no security line |
| `a_job_model_wins_for_both_reviewers` | `model_fixture(1, &["a.txt", "b.txt"], false)`, then set the job model to `claude-opus-5-5` as `set_job_model` does | both `claude-opus-5-5`, no security line |
| `with_no_large_model_there_is_no_security_line` | as `model_fixture(1, &["a.txt", "b.txt"], false)` but `reviewer_model_large = None` | both `sonnet`, no security line |
| `a_skipped_security_review_writes_no_model_line` | `model_fixture(1, &["docs/a.md", "docs/guide/b.md"], false)` | code `opus`, security model is `None`, no security line |

- [ ] **Step 3: Run** `cargo test -j4 -p factory-engine --test multi_review`. Expected: FAIL in `a_large_safe_diff_reviews_security_on_the_normal_model` with `left: Some("opus")` and `right: Some("sonnet")`. The other new tests pass.
- [ ] **Step 4: Pick the security model** in `review_stage_as`, beside `model`: the job model if set, else `model` when `risky` or `config.security_large_on_size`, else `config.reviewer_model`. Pass it to `security_spec_with_model`. Write the ledger line with `self.ruling` only when `"security"` is in `to_run` and its model differs from `model`.
- [ ] **Step 5: Run** `cargo test -j4 -p factory-engine --test multi_review`, then `--test review_decide` and `--test job_model` the same way. Expected: PASS.
- [ ] **Step 6: Update `docs/reference/software-factory.md`,** the two places about the reviewer model (near lines 59 and 74): the security reviewer moves to the large model for a risky diff, and for size alone only with `security_large_on_size`.
- [ ] **Step 7: Run** `cargo fmt -p factory-engine` and `cargo clippy -j4 -p factory-engine --all-targets -- -D warnings`. Expected: no warning.

Next plan: none
