# Approve under lease 1: lock first, then decide once

> **Spec:** docs/superpowers/specs/2026-12-13-approve-under-lease-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** An approve and a rework of the same job never mix: whichever takes the job lease first wins, and the other is refused and changes nothing.

**Commit:** fix(approve): judge the job under its lease

**Architecture:** `approve` takes the project and job lease, reads the job once and runs every check on that copy. `rework` takes the job lease alone, then reads and decides. One small function guards the stage move inside the board update, for the case that `cancel --force` changes a leased job.

**Tech Stack:** Rust.

## Global Constraints

- Run cargo from the repo root with `-j4` and `-p <crate>`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")` and `expect_err`.
- Code comments are short full sentences that end with a period. No emojis.
- Before finishing a task run `cargo fmt -p <crate>` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings` for each crate touched.
- No `Cargo.toml` changes and no new files in `crates/`.
- No board, ledger or event format change and no new setting.
- `cancel`, `retry`, `sync`, `run` and the lease functions in `factory-engine` do not change.
- `rework` never takes the project lease, so a parked job can be reworked while another job runs.
- The order of the approve checks and every existing refusal text stay as they are.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-core/src/board.rs` | `moved_refusal`, the rule for a sent head |
| `crates/factory-supervisor/src/admit.rs`, `api/write.rs` | tests of that rule at the queue and the API |
| `crates/factory-cli/src/commands.rs` | `approve`, `rework` and the guarded stage move |
| `crates/factory-cli/tests/project_lease_cli.rs`, `new_to_merged.rs` | the behaviour through the real commands |
| `docs/guides/factory-user-guide.md`, `docs/reference/factory-admin-manual.md`, `software-factory.md`, `factoryd-api.md` | the rules and refusals |

## Review Focus

1. The checks of approve run before the lease again after a later edit. Pinned by `approve_judges_the_job_only_under_the_lease`.
2. A refused rework has already written a file, a ledger line or a waiver. Pinned by `rework_is_refused_while_the_job_is_leased` and `a_refused_rework_keeps_the_waiver`.
3. A rework is blocked because another job of the project runs. It must work. Pinned by `rework_works_in_a_busy_project_and_releases_its_lease`.
4. A forced cancel, with or without a rework after it, lands between the judgement and the stage move. Nothing may merge. Pinned by `only_the_judged_job_moves_to_approve`.
5. A typo in the job id while the project is busy. The user must read that the job does not exist. Pinned by `an_unknown_job_is_named_in_a_busy_project`.

---

### Task 1: A head for a job that has none

**Files:**
- Modify: `crates/factory-core/src/board.rs` (`Job::moved_refusal`)
- Modify: `docs/reference/factoryd-api.md` (the approve row)
- Test: the tests modules of `board.rs`, `crates/factory-supervisor/src/admit.rs` and `crates/factory-supervisor/src/api/write.rs`

**Interfaces:**
- Produces: `pub fn moved_refusal(&self, seen: &str) -> Option<String>` keeps its signature. For a job with no head it now returns `job <id> has no commit, but you approved <first 7 characters of seen>, look at it again`. `queue_approve` and the CLI already call it, so both refuse without further code. The rule is pure, so it needs no port.

- [ ] **Step 1: Read** `moved_refusal` and its tests in `board.rs`, `queue_approve` and `queue_approve_stores_the_head` in `admit.rs`, and `an_outdated_head_is_a_conflict` in `api/write.rs`.

- [ ] **Step 2: Write the failing tests.** In `board.rs`, remove the two lines about a job without a head from `a_head_compares_without_case` and add:

```rust
#[test]
fn a_head_for_a_job_without_one_is_refused() {
    let j = job_with_head(None);
    assert_eq!(
        j.moved_refusal(&"a".repeat(40)).as_deref(),
        Some("job 012 has no commit, but you approved aaaaaaa, look at it again")
    );
}
```

In `admit.rs`:

```rust
#[test]
fn queue_approve_refuses_a_head_for_a_job_without_one() {
    let (_t, home) = fixture();
    parked(&home, r#""cancelled":false"#);
    let a = "a".repeat(40);
    let err =
        queue_approve(&home, "good", "1", true, None, None, Some(&a), 1).expect_err("no commit");
    assert!(matches!(&err, Refusal::Conflict(m) if m.contains("has no commit")), "{err:?}");
    assert!(queue::list(&home).is_empty());
}
```

In `api/write.rs`, `a_head_for_a_job_without_one_is_a_conflict` follows `an_outdated_head_is_a_conflict`: the job is parked with `"cancelled":false` and no head, the body is `{"head": <40 times a>, "without_review": true}`, the code is `(409, "conflict")`, the message contains `has no commit`, and `queued(&f)` is 0.

- [ ] **Step 3: Run** `cargo test -j4 -p factory-core a_head_for_a_job_without_one` and `cargo test -j4 -p factory-supervisor a_job_without_one`. Expected: the core test fails with `left: None`, and the two supervisor tests fail because the approve is queued.

- [ ] **Step 4: Implement** the refusal in `moved_refusal` and correct its doc comment, which says that a job with no head cannot have moved.

- [ ] **Step 5: Run** `cargo test -j4 -p factory-core` and `cargo test -j4 -p factory-supervisor`. Expected: all pass, with 1 and 2 new tests.

- [ ] **Step 6: Update** the approve row of `factoryd-api.md`: a `head` for a job without one is `409 conflict` and queues nothing.

### Task 2: Approve judges under the leases

**Files:**
- Modify: `crates/factory-cli/src/commands.rs` (`approve`; delete `refuse_if_moved` and `take_leases_then_recheck`)
- Modify: `docs/guides/factory-user-guide.md` (6.5), `docs/reference/factory-admin-manual.md` (the `approve` row), `docs/reference/software-factory.md` (the approve row)
- Test: the tests module of `commands.rs`, `crates/factory-cli/tests/project_lease_cli.rs`, `crates/factory-cli/tests/new_to_merged.rs`

**Interfaces:**
- Consumes: `Driver::hold_project(&self, job: &str)`, `Driver::renew_lease(&self, id: &str)`, `LeaseGuard`, `Job::moved_refusal`, `Job::approve_refusal`, `factory_engine::resume_logged`, `factory_engine::set_stage_logged`. The leases and the board store are concrete engine types, so there is no port for them.
- Produces, private in `commands.rs`:

```rust
/// Moves a judged job to approve. Refused when the job left needs-human or approve, was cancelled
/// or has another head than `judged`, which only a forced cancel can cause under the lease.
fn move_to_approve(job: &mut Job, judged: Option<&str>, now: f64) -> Result<(), String>;
```

- [ ] **Step 1: Read** `approve`, `LeaseGuard`, `retry` and the two helpers in `commands.rs`, `BoardStore::update_job` in `crates/factory-engine/src/store.rs`, `cancel` in `commands.rs` for the pattern of a refusal returned out of a board update, and `Fixture`, `hold_project`, `new_job` and `job_lease` in the lease tests.

- [ ] **Step 2: Write the failing unit test** in `commands.rs`. Delete `a_head_that_moves_before_the_lease_is_refused` and `a_head_that_moves_while_the_leases_are_taken_is_refused`, whose helpers go away.

```rust
#[test]
fn only_the_judged_job_moves_to_approve() {
    let a = "a".repeat(40);
    let b = "b".repeat(40);
    let job = |stage: Stage| {
        let mut j = factory_core::Job::new("012", "d", "s", "2026-10-16", "f", 1.0);
        j.head = Some(a.clone());
        j.set_stage(stage, None, true, 2.0).expect("stage");
        j
    };
    for stage in [Stage::NeedsHuman, Stage::Approve] {
        let mut j = job(stage);
        move_to_approve(&mut j, Some(&a), 3.0).expect("moves");
        assert_eq!(j.stage, Stage::Approve);
    }
    for stage in [Stage::Build, Stage::Review, Stage::Merged] {
        let mut j = job(stage);
        let err = move_to_approve(&mut j, Some(&a), 3.0).expect_err("wrong stage");
        assert!(err.contains("changed while it was being approved"), "{err}");
        assert_eq!(j.stage, stage);
    }
    let mut moved = job(Stage::NeedsHuman);
    moved.head = Some(b);
    move_to_approve(&mut moved, Some(&a), 3.0).expect_err("another head");
    assert_eq!(moved.stage, Stage::NeedsHuman);
    let mut cancelled = job(Stage::NeedsHuman);
    cancelled.cancelled = true;
    move_to_approve(&mut cancelled, Some(&a), 3.0).expect_err("cancelled");
    assert_eq!(cancelled.stage, Stage::NeedsHuman);
}
```

- [ ] **Step 3: Write the failing command tests** in `project_lease_cli.rs`. A live owner is `format!("driver-{}-1", std::process::id())`. Full example:

```rust
#[test]
fn approve_judges_the_job_only_under_the_lease() {
    // The job is in stage build, so a check before the lease would name the stage.
    let fx = Fixture::new();
    new_job(&fx);
    fx.hold_lease("001", &format!("driver-{}-1", std::process::id()));
    let e = fx.run(&["approve", "1"]).expect_err("leased");
    assert!(e.to_string().contains("leased by driver-"), "{e}");
    hold_project(&fx, "someone-else", now_secs());
    let e = fx.run(&["approve", "1"]).expect_err("busy");
    assert!(e.to_string().contains("project is busy"), "{e}");
}
```

| Test | Setup | Assertion |
|---|---|---|
| `approve_is_refused_while_the_job_is_leased` | a job that `run` parked (`Fixture::with_risk_path("docs/**")`), then the job lease of a live owner | error contains `leased by driver-`; the board entry, the main tip and every file of the job folder are equal before and after; the project lease is free again (`status` starts with `project: free`) |
| `a_refused_approve_releases_both_leases` | a job in stage `build`, no lease held | error contains `is in stage build`; `job_lease(&fx)` is `None`; `status` starts with `project: free` |
| `an_unknown_job_is_named_in_a_busy_project` | project lease of `someone-else` | `approve 99` fails with `no job with id 099` |

Write one helper in that file that returns every file of the job folder with its content, and use it in all "before and after" tests.

In `new_to_merged.rs`, `an_approve_after_a_rework_is_refused`: `parked_with_changes()`, then `rework 1 "fix the token"`, then `approve 1 --waive x --head <the head before the rework>`. The error contains `is in stage build`, the stage stays `build`, the main tip is unchanged, no `waivers.json` exists, and the round's `user-note-r<N>.md` still holds the note.

- [ ] **Step 4: Run** `cargo test -j4 -p factory-cli --test project_lease_cli` and `cargo test -j4 -p factory-cli --lib only_the_judged`. Expected: the unit test does not compile, `cannot find function move_to_approve`. Of the command tests, `approve_judges_the_job_only_under_the_lease` fails with `job 001 is in stage build`. The others may pass already, because they pin behaviour that must stay.

- [ ] **Step 5: Implement `approve`** in this order: the head format, the two reasons, `ctx.runnable()`, the driver, a board read that only proves the job exists, the project lease, the job lease with its `LeaseGuard`, then one read of the job. Every check and everything after it uses that one copy. Nothing read before the leases is used again. The board update calls `move_to_approve` with the head of that copy and turns its refusal into `CliError::Refused`.

- [ ] **Step 6: Implement `move_to_approve`.** From `needs-human` it uses `resume_logged`, from `approve` `set_stage_logged`. Every refusal reads `job <id> changed while it was being approved, look at it again`.

- [ ] **Step 7: Run** `cargo test -j4 -p factory-cli`. Expected: all pass, with the 1 new unit test and the 5 new command tests, and the existing `a_refused_head_changes_nothing` and `approve_with_the_right_head_merges` among them.

- [ ] **Step 8: Update the docs.** User guide 6.5: the `--head` row says that the job is judged once, under the leases, and the refusal table gets rows for `job N moved from X to Y since you approved it, look at it again`, `job N has no commit, but you approved X, look at it again`, `head must be 40 hexadecimal characters`, `job N changed while it was being approved, look at it again`, `job is leased by <owner> for another <n> seconds`, and the busy project with its exit code 75. Admin manual: the `approve` row lists `--head <sha>`. `software-factory.md`: the approve row says that the job is judged under the project and job lease, and that when the base moved an approve merges a newer sync commit that was checked and reviewed again.

### Task 3: Rework takes the job lease

**Files:**
- Modify: `crates/factory-cli/src/commands.rs` (`rework`)
- Modify: `docs/guides/factory-user-guide.md` (6.6), `docs/reference/software-factory.md` (the rework row), `docs/reference/factoryd-api.md` (the rework row)
- Test: `crates/factory-cli/tests/project_lease_cli.rs`, `crates/factory-cli/tests/new_to_merged.rs`

**Interfaces:**
- Consumes: `Driver::hold_job(&self, id: &str) -> Result<JobGuard<'_>, EngineError>`, which takes the job lease without the project lease and releases it when the guard is dropped. The lease is a concrete engine type, so there is no port for it.
- Produces: no new name. `rework` keeps its signature and its texts.

- [ ] **Step 1: Read** `rework` in `commands.rs`, `hold_job` and `JobGuard` in `crates/factory-engine/src/compat.rs`, how `tickets` in `commands.rs` uses `hold_job`, and `a_rework_supersedes_a_waiver_that_never_merged` in `new_to_merged.rs`.

- [ ] **Step 2: Write the failing tests.** Full example, in `new_to_merged.rs`:

```rust
#[test]
fn a_refused_rework_keeps_the_waiver() -> TestResult {
    let sc = parked_with_changes()?;
    // A dirty main parks the waived approve as main busy.
    std::fs::write(sc.root.join("README.md"), "dirty\n")?;
    let out = sc.run(&["approve", "1", "--waive", "accepted for now"])?;
    assert!(out.contains("main busy"), "{out}");
    std::fs::write(sc.root.join("README.md"), "demo\n")?;
    let store = factory_engine::BoardStore::new(
        &factory_core::Layout::in_repo(&sc.root).board_file(),
        std::time::Duration::from_secs(15),
    );
    let owner = format!("driver-{}-1", std::process::id());
    factory_engine::acquire_lease(&store, "001", &owner, 600.0, factory_engine::now_secs())?;
    let e = sc
        .run(&["rework", "--force", "--", "1", "fix it"])
        .expect_err("leased");
    assert!(e.to_string().contains("leased by driver-"), "{e}");
    let waivers: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(job_file(&sc, "waivers.json"))?)?;
    assert_eq!(waivers[0]["superseded"], false, "{waivers}");
    Ok(())
}
```

If a waiver that is not superseded leaves the field out of the file, assert that it is not `true` instead.

In `project_lease_cli.rs`:

| Test | Setup | Assertion |
|---|---|---|
| `rework_is_refused_while_the_job_is_leased` | a job that `run` parked, then the job lease of a live owner | error contains `leased by driver-`; the board entry and every file of the job folder are equal before and after |
| `rework_judges_the_job_only_under_the_lease` | a job in stage `build` with the job lease of a live owner | error contains `leased by driver-`, not `is in stage build` |
| `rework_works_in_a_busy_project_and_releases_its_lease` | a job that `run` parked, the project lease of `someone-else` | the rework prints `back to build`; `job_lease(&fx)` is `None`; the project lease still belongs to `someone-else` |
| `rework_takes_over_a_dead_owner_lease` | a job that `run` parked, the job lease of `DEAD_OWNER` | the rework prints `back to build` |
| `an_unknown_job_is_named_in_a_busy_project` (exists) | as it is | `rework 99 note` also fails with `no job with id 099` |

- [ ] **Step 3: Run** `cargo test -j4 -p factory-cli --test project_lease_cli rework` and `cargo test -j4 -p factory-cli --test new_to_merged a_refused_rework`. Expected: `a_refused_rework_keeps_the_waiver`, `rework_is_refused_while_the_job_is_leased` and `rework_judges_the_job_only_under_the_lease` fail. The others pin behaviour that must stay.

- [ ] **Step 4: Implement `rework`** in this order: the note check, the driver, a board read that only proves the job exists, `hold_job`, then the read of the job and everything after it as today. The guard lives until the function returns.

- [ ] **Step 5: Run** `cargo test -j4 -p factory-cli`. Expected: all pass, with 5 new tests, and `other_commands_are_not_blocked_by_a_held_lease` and `a_rework_supersedes_a_waiver_that_never_merged` among them.

- [ ] **Step 6: Update the docs.** User guide 6.6: a rework is refused with `job is leased by <owner> for another <n> seconds` while another command works on this job, it changes nothing then, and another running job of the project does not block it. `software-factory.md`: the rework row names the job lease. `factoryd-api.md`: the rework row says that a leased job is `409 conflict`.

Next plan: none
