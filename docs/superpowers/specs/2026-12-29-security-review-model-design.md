# Keep the security review on the normal model when only size picked the large one

## Goal

A large diff that is not risky no longer runs the security review on the large reviewer model, unless the project asks for it with a new setting.

## Overview

The driver picks one reviewer model per review and uses it for every role. The large model (Opus by default) is picked when the diff is risky or the round changes more than `reviewer_large_over_lines` (800) lines.

A study of jobs 118 to 149 on 2026-12-29 (32 jobs, $85.3 at list prices) found that Opus reviews were $27.9, a third of all spend. Both round 1 reviewers load the whole diff. In 8 reviews where only the size picked Opus, the security reviewer approved all 8. It asked for changes 3 times in 13 risky reviews. The expected saving is $0.2 to $0.3 per large job. The sample is small and does not show that the normal model would miss nothing.

## Current state

| Part | Today | Where |
|---|---|---|
| Choice | `reviewer_model_for(changed_lines, risky)` returns the large model when it is set and `risky` or `changed_lines > reviewer_large_over_lines` | `crates/factory-engine/src/specs.rs:563` |
| Job model | A job's `--model` replaces the choice for every role | `crates/factory-engine/src/review.rs:121` |
| Ledger | `review model: <model> (<reason>)` when the model is not `reviewer_model` | `crates/factory-engine/src/review.rs:123` |
| Security spec | `security_spec_with_model` gets the same `model` as the code reviewer | `crates/factory-engine/src/review.rs:198` |

Gap: a project cannot give the two roles different models.

## Non-goals

- No change to which model the code reviewer gets.
- No change for a risky diff: both reviewers get the large model.
- No change to when the security review runs or is skipped.
- No separate line threshold or separate model name for security.

## Design

```
job --model set? ------------------------------ yes -> that model for both roles
   | no
code model = reviewer_model_for(lines, risky)
   |
security: risky, or security_large_on_size ---- yes -> code model
                                                no  -> reviewer_model
```

### 1. The setting

- `security_large_on_size`, a boolean in `Config`, default `false`.
- `false`: a diff that is large but not risky gives the security reviewer `reviewer_model`.
- `true`: the security reviewer gets the same model as the code reviewer, as today.
- It is listed in the settings block beside `reviewer_large_over_lines` (`crates/factory-core/src/settings_block.rs`), so `factory project show` prints it.
- Like every `Config` key, it can be set in `project.toml`. A value that is not a boolean is a config error.

### 2. The choice

In `review_stage_as`, the security model is worked out once, beside `model`:

- With a job model, it is the job model.
- Else with `risky`, or with `security_large_on_size`, it is `model`.
- Else it is `config.reviewer_model`.

`security_spec_with_model` gets this value. The code reviewer keeps `model`. A rebase review runs both roles and follows the same rule. A sync review runs only the code reviewer, so nothing changes there.

### 3. The ledger

The existing `review model:` line does not change. When the security review runs and its model differs from the code model, one more line follows:

```
Ruling: security review model: claude-sonnet-5-5 (size only, security_large_on_size is off)
```

It is not written when the security review is skipped or not held by the job.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| `reviewer_model_large` unset | Both roles get `reviewer_model`, no new line |
| `reviewer_model_large` equals `reviewer_model` | Both get the same model, no new line |
| Diff both risky and over the threshold | Risky wins: both get the large model |
| Risky diff cleared by the Cargo lock check | It counts as not risky, so size alone applies |
| Exactly `reviewer_large_over_lines` changed lines | Both get `reviewer_model`, as today |
| Job started with `--model` or `--opus` | Both get the job model |
| `agent_cli = "codex"` | Same rule with the configured model names |
| Security review skipped for a docs-only round | No new line |

## Testing

`crates/factory-core/src/config.rs`:

- `security_large_on_size_defaults_off_and_parses`: the default is `false`, `true` parses, `"yes"` is an error.

`crates/factory-engine/tests/multi_review.rs`, with `reviewed_fixture_with`, `reviewer_model = "sonnet"` and `reviewer_model_large = Some("opus")`. Each test reads the model of the `reviewer` and `security-review` specs:

- `a_large_safe_diff_reviews_security_on_the_normal_model`: threshold 1, two safe files. Code `opus`, security `sonnet`, and the ledger holds `security review model: sonnet (size only, security_large_on_size is off)`.
- `security_large_on_size_keeps_the_large_model`: the same with the setting `true`. Both `opus`, no security line.
- `a_risky_diff_gives_both_reviewers_the_large_model`: a risky file. Both `opus`, no security line.
- `a_job_model_wins_for_both_reviewers`: job model set, large safe diff. Both get the job model.
- `a_skipped_security_review_writes_no_model_line`: docs-only files over the threshold.

Commands:

```bash
cargo test -j4 -p factory-core security_large_on_size
cargo test -j4 -p factory-engine --test multi_review
cargo test -j4 -p factory-engine --test review_decide
```

## Files changed

| File | Change |
|---|---|
| `crates/factory-core/src/config.rs` | the field, its default and its test |
| `crates/factory-core/src/settings_block.rs` | the key in the settings block |
| `crates/factory-engine/src/review.rs` | the security model and the ledger line |
| `crates/factory-engine/tests/multi_review.rs` | the tests above |
| `docs/reference/project-toml-reference.md` | one row beside `reviewer_large_over_lines` |
| `docs/reference/software-factory.md` | the reviewer model text says security needs risk or the setting |

## Constraints

- No unwrap in production code.
- `config.rs` and `review.rs` are listed in `.factory/override.toml` as risk paths, so this job waits for the owner to approve it.

## Acceptance criteria

- With default settings, a safe diff over the threshold reviews code on the large model and security on `reviewer_model`.
- With `security_large_on_size = true`, both roles get the large model, as today.
- A risky diff gives both roles the large model with either value.
- A job model is used by both roles.
- The ledger names the security model when it differs from the code model, and only when the security review runs.
- `factory project show` lists `security_large_on_size`.
- A value that is not a boolean stops the config from loading.

## Out of scope

- Merging the code and security reviews into one pass.
- Changing `reviewer_large_over_lines` or the diff the reviewers read.

## Decisions

- How is the security model controlled? Options: A a new setting, off by default; B change the behaviour with no setting; C a separate line threshold. Chosen: A. Decided by: user
- What happens on a risky diff? Options: large model for both, normal model for security. Chosen: large for both. Decided by: call
- Does a job model still win? Options: yes for both roles, only for the code reviewer. Chosen: yes for both. Decided by: call
- Is the security model recorded? Options: a second ledger line when it differs, change the existing line. Chosen: a second line, so existing readers and tests keep their line. Decided by: call
