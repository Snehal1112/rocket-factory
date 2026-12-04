# A flagged format rule keeps its fail-on-output flag whatever rule planned the command first

Date: 2026-12-04. Item 2 of the 2026-12-04 adviser review of the uncommitted `format_fails_on_output` change. Three advisers (security, architecture, correctness) found the same bug independently.

## Intent

`format_fails_on_output` makes a `format` command of a rule fail when it exits 0 but prints to stdout (for example `gofmt -d .`). `plan_checks_in` in `crates/factory-checks/src/plan.rs` dedupes commands with `seen.insert(cmd.clone())` and records the flag only inside that `if`. When an earlier rule already planned the same command string, the later, flagged rule is skipped and its flag is lost. The format gate then passes a diff that has unformatted files. The result depends on rule order, and nothing documents it.

Example: a project rule `commands = ["gofmt -d ."]` listed before the go preset rule with `format = ["gofmt -d ."]` and `format_fails_on_output = true`. Today `fails_on_output("gofmt -d .")` is false.

Success: if any matching rule lists a command in its `format` list and sets `format_fails_on_output`, the plan marks that command fail-on-output, in any rule order.

## Goals

1. `CheckPlan.fail_on_output` contains a command when any matching rule lists it in `format` with `format_fails_on_output = true`.
2. The rule order no longer changes `fails_on_output`.
3. The flag can only make a gate stricter. It never removes a flag another rule set.

## Non-goals

- **The gate label.** `gate_of` stays first-rule-wins, pinned by `the_first_rule_that_plans_a_command_decides_its_gate`. Only the flag changes.
- **Commands in the `commands` or `lint` lists.** The flag applies to `format` templates only, as documented in `config.rs` and `project-toml-reference.md`.
- **Checking stderr.** The check stays stdout-only (`run.rs`, pinned by `a_fail_on_output_command_ignores_stderr`).
- **Command order and dedupe.** A command is still planned once, in the position of the first rule that planned it.

## Design

In the `for cmd in valid` loop, move the `fail_on_output.insert` out of the `seen.insert` guard. The flag is decided by the rule and the template's gate, not by whether this rule planned the command first. The rest of the loop is unchanged. No config, serde or doc change: the documented behaviour ("a format command of a flagged rule fails on output") becomes true in every order.

## Tests

All in `crates/factory-checks/src/plan.rs`, next to `only_format_commands_of_a_flagged_rule_fail_on_output`:

- an unflagged rule that plans the command first, then a flagged rule that lists it in `format`: the command fails on output;
- the same two rules in the other order: still fails on output;
- a flagged rule that lists the command in `commands`, not `format`: not fail-on-output;
- the command is planned once and `gate_of` still reports the first rule's gate.
