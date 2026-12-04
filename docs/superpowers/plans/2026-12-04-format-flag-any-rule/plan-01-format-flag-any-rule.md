# Format Flag Any Rule Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **Spec:** docs/superpowers/specs/2026-12-04-format-flag-any-rule-design.md

**Goal:** A command listed in the `format` list of a rule with `format_fails_on_output = true` fails on output, whatever rule planned it first.

**Commit:** fix(checks): keep the format fail-on-output flag across rules

**Architecture:** One loop change in `plan_checks_in`: the `fail_on_output` insert moves out of the `seen.insert` guard. Gate labels and command order are untouched.

**Tech Stack:** Rust, `factory-checks`.

## Global Constraints

- cargo commands are per crate with `-j4`, never `--workspace` or `--all`, never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")`. No `#[allow(...)]`.
- `gate_of` stays first-rule-wins. A command is planned once, at the position of the first rule that planned it.
- Code comments are short full sentences ending with punctuation. No emojis.

## Review Focus

- A flagged rule listed before an unflagged one that plans the same command: the flag must stay (already works, pinned so a fix cannot break it).
- A flagged rule that lists the command under `commands` or `lint`, not `format`: no flag.
- The same format command expanded from `{crate}` for two crates: each expanded command gets the flag.

---

### Task 1: Set the flag outside the dedupe guard

**Files:**
- Modify: `crates/factory-checks/src/plan.rs:176-188` (the `for cmd in valid` loop)
- Test: `crates/factory-checks/src/plan.rs` (`mod tests`, after `only_format_commands_of_a_flagged_rule_fail_on_output`)

**Interfaces:**
- Consumes: `gate_rule(commands, format, lint) -> CheckRule`, `paths(&[&str]) -> Vec<String>`, `plan_checks_in(&[String], &Config, Option<&Workspace>) -> CheckPlan`, `CheckPlan::fails_on_output(&str) -> bool`, `CheckPlan::gate_of(&str) -> Option<&str>`.
- Produces: no new names.

- [ ] **Step 1: Write the failing tests**

Add these tests, each building `Config { checks: vec![...], ..Config::default() }` with `gate_rule` and setting `format_fails_on_output = true` on the flagged rule. Use the path `crates/a.go` and the command `gofmt -d .`.
  - `a_flagged_format_rule_after_an_unflagged_one_still_fails_on_output`: rule 1 `gate_rule(&["gofmt -d ."], &[], &[])`, rule 2 flagged `gate_rule(&[], &["gofmt -d ."], &[])`. Assert `plan.commands == ["gofmt -d ."]`, `plan.fails_on_output("gofmt -d .")`, and `plan.gate_of("gofmt -d .") == None` (the first rule decides the gate).
  - `a_flagged_format_rule_before_an_unflagged_one_still_fails_on_output`: flagged format rule first, then `gate_rule(&[], &["gofmt -d ."], &[])`. Assert `fails_on_output` is true and `gate_of` is `Some("format")`.
  - `the_flag_does_not_apply_to_commands_or_lint_lists`: one flagged rule `gate_rule(&["gofmt -d ."], &[], &["go vet ./..."])`. Assert `fails_on_output` is false for both commands.

- [ ] **Step 2: Run the tests to verify the first one fails**

Run: `cargo test -j4 -p factory-checks a_flagged_format_rule`
Expected: `a_flagged_format_rule_after_an_unflagged_one_still_fails_on_output` FAILS on the `fails_on_output` assertion; the "before" test passes.

- [ ] **Step 3: Move the insert out of the `seen.insert` guard**

In `plan_checks_in`, inside `for cmd in valid`, keep `commands.push` and `gates.insert` under `if seen.insert(cmd.clone())`, and run `if gate == Some("format") && rule.format_fails_on_output { fail_on_output.insert(cmd.clone()); }` for every `cmd`, outside that guard. The loop variable `gate` is the `Option<&'static str>` from `templates(rule)`, so compare it as an option.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -j4 -p factory-checks`
Expected: all pass, including `the_first_rule_that_plans_a_command_decides_its_gate`, `only_format_commands_of_a_flagged_rule_fail_on_output` and `the_go_preset_format_gate_fails_on_output`.

- [ ] **Step 5: Lint and commit**

Run: `cargo clippy -j4 -p factory-checks -- -D warnings` and `cargo fmt --check -p factory-checks`. Expected: no output.

```bash
git add crates/factory-checks/src/plan.rs
git commit -m "fix(checks): keep the format fail-on-output flag across rules"
```
