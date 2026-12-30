# Cache tokens and cost on the job card

> Replaced and never built. Do not build from this plan. See the [job cost chart design](../../specs/2026-12-28-job-cost-chart-design.md).

> **Spec:** docs/superpowers/specs/2026-12-14-job-card-cache-and-cost-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** The dashboard job card shows the job's cache read, cache write and output tokens, and its estimated cost in US dollars.

**Commit:** feat(dashboard): show cache tokens and job cost

**Architecture:** `factory-agent` reads `total_cost_usd` from the `result` event. The engine turns it into each run's own cost and adds that to two new optional board fields. The dashboard reads them, together with the four token counters the board already holds.

**Tech Stack:** Rust, plain JavaScript (`node:test`).

## Global Constraints

- Run cargo from the repo root with `-j4` and `-p <crate>`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")`.
- Code comments are short full sentences that end with a period. No emojis.
- Before finishing a task run `cargo fmt -p <crate>` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings` for each crate touched.
- New board fields are optional and skipped when empty, so old boards load unchanged.
- Money is stored as whole micro-dollars in a `u64`, never as a float.
- The budget stays in weighted tokens. No new setting, no new dependency and no new file under any `src/` folder.
- No cost in `factory tokens`, `factory costs` or the cost panel.

## Claude Code behaviour this plan relies on

Tested on Claude Code 2.1.346 on 2026-12-14 with three runs of one session: `usage` covers only the current run, while `total_cost_usd` and `modelUsage` are running totals for the whole session. A resumed run's own cost is therefore its total minus the total the session reported before.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-agent/src/stream.rs` | parse `total_cost_usd` |
| `crates/factory-agent/src/child.rs`, `run.rs` | carry the session total on `AgentRun` |
| `crates/factory-core/src/board.rs` | the two job fields and the tally rule |
| `crates/factory-engine/src/ports.rs` | the run's own cost, the usage line, the tally |
| `dashboard/src/model.rs`, `state.rs` | read the fields and put them on the token view |
| `dashboard/static/board.js`, `dashboard.css` | the cost figure and the cache line |
| `docs/reference/software-factory.md` | the card description |

## Review Focus

1. A job that already has tokens when the new driver first prices a run has earlier runs with no figure. It must show as partial. Pinned by `a_job_with_earlier_unpriced_tokens_is_partial`.
2. A resumed session with no earlier total on record must not charge the whole session to one run. Pinned by `a_resumed_run_with_no_earlier_total_has_no_own_cost`.
3. A crashed run can report a cost of zero. It is no figure, not a free run. Pinned by `a_zero_total_cost_is_no_cost`.
4. A run that used no tokens, such as a failed start, must not mark the job partial. Pinned by `an_empty_run_does_not_mark_partial`.
5. A total below the earlier one means the session was not restored. The reported figure is then the run's cost. Pinned by `a_smaller_total_is_the_runs_own_cost`.

---

### Task 1: Read the session cost

**Files:**
- Modify: `crates/factory-agent/src/stream.rs`, `child.rs`, `run.rs`
- Test: `crates/factory-agent/tests/stream.rs`

**Interfaces:**
- Produces: `AgentRun::session_cost_micro_usd: Option<u64>`, `None` in `AgentRun::done` and `AgentRun::failed`.
- Produces: `AgentStream::session_cost_micro_usd(&self) -> Option<u64>` with a default body of `None`. Only `StreamState` overrides it, so Codex runs have no figure.

- [ ] **Step 1: Write the failing tests** in `tests/stream.rs`. Each feeds one line to a `StreamState`:

```rust
fn cost_of(line: &str) -> Option<u64> {
    let mut state = StreamState::default();
    state.feed(line);
    state.session_cost_micro_usd()
}

#[test]
fn the_result_event_gives_the_session_cost_in_micro_dollars() {
    assert_eq!(
        cost_of(r#"{"type":"result","subtype":"success","total_cost_usd":0.01087948}"#),
        Some(10_879)
    );
}

#[test]
fn a_zero_total_cost_is_no_cost() {
    assert_eq!(cost_of(r#"{"type":"result","total_cost_usd":0}"#), None);
    assert_eq!(cost_of(r#"{"type":"result","total_cost_usd":-1.5}"#), None);
    assert_eq!(cost_of(r#"{"type":"result","total_cost_usd":"3"}"#), None);
    assert_eq!(cost_of(r#"{"type":"result"}"#), None);
}
```

Use the way other tests in the file build a `StreamState` if it has no `Default`.

- [ ] **Step 2: Run** `cargo test -j4 -p factory-agent --test stream`. Expected: compile error, no method `session_cost_micro_usd`.

- [ ] **Step 3: Implement.** `on_result` keeps `total_cost_usd` as `(usd * 1e6).round()` only when it is a finite number above zero. `child.rs` sets the new `AgentRun` field from the trait method. Fix any full `AgentRun { .. }` literal the compiler reports.

- [ ] **Step 4: Run** `cargo test -j4 -p factory-agent` and `cargo check -j4 -p factory-engine --all-targets`. Expected: PASS.

### Task 2: Record each run's own cost

**Files:**
- Modify: `crates/factory-core/src/board.rs`, `crates/factory-engine/src/ports.rs`
- Test: the test modules of both files, and `crates/factory-engine/tests/task_carry.rs`

**Interfaces:**
- Consumes: `AgentRun::session_cost_micro_usd`.
- Produces, on the board's `Job`:

```rust
/// Estimated cost of the job's priced runs, in millionths of a US dollar.
pub cost_micro_usd: Option<u64>,
/// Runs that used tokens and reported no cost.
pub cost_unpriced_runs: u32,

/// Call before `tokens.add`, so tokens from an older driver are still visible as unpriced.
pub fn add_run_cost(&mut self, own: Option<u64>, used_tokens: bool);
```

- Produces, in `ports.rs`: `fn own_cost(total: Option<u64>, resumed: bool, previous: Option<u64>) -> Option<u64>` and `fn previous_session_cost(usage_jsonl: &str, session_id: &str) -> Option<u64>`.
- Produces, on each `usage.jsonl` line: `session_id`, `session_cost_micro_usd` (the total Claude Code reported) and `cost_micro_usd` (this run's own cost). Each is `null` when unknown.

- [ ] **Step 1: Write the failing tests.**

In `board.rs`, on a new job built the way the module's other tests build one:
  - `priced_runs_add_up`: `add_run_cost(Some(500), true)` then `add_run_cost(Some(300), true)` gives `Some(800)` and `0` unpriced.
  - `a_run_without_a_figure_is_unpriced`: `add_run_cost(None, true)` gives `None` and `1`.
  - `an_empty_run_does_not_mark_partial`: `add_run_cost(None, false)` gives `None` and `0`.
  - `a_job_with_earlier_unpriced_tokens_is_partial`: after `tokens.add(1, 2, 3, 4)`, `add_run_cost(Some(500), true)` gives `Some(500)` and `1`.
  - `a_board_without_cost_loads_and_saves_unchanged`: a job with neither field serializes with neither `cost_micro_usd` nor `cost_unpriced_runs`.

In `ports.rs`:
  - `a_fresh_run_costs_its_total`: `own_cost(Some(500), false, None) == Some(500)`.
  - `a_resumed_run_costs_the_difference`: `own_cost(Some(800), true, Some(500)) == Some(300)`.
  - `a_resumed_run_with_no_earlier_total_has_no_own_cost`: `own_cost(Some(800), true, None) == None`.
  - `a_smaller_total_is_the_runs_own_cost`: `own_cost(Some(200), true, Some(500)) == Some(200)`.
  - `the_last_total_of_the_session_is_the_previous_one`: for lines with session `a` at 100, session `b` at 900, session `a` at 300, then session `a` with `null`, plus one broken line, `previous_session_cost(text, "a") == Some(300)` and `"c"` gives `None`.

In `task_carry.rs`, `a_carried_builder_is_charged_only_its_own_cost`: with `builder_carry_session = true`, wrap `Tagged` in a runner that sets `session_cost_micro_usd` to `Some(500)` on the first builder run and `Some(800)` on the second. After two `build_stage` calls the job's `cost_micro_usd` is `Some(800)`, `cost_unpriced_runs` is `0`, and the `cost_micro_usd` values in `usage.jsonl` are `500` and `300`. `Tagged` must keep the same session id across the two runs, as a resume does.

- [ ] **Step 2: Run** `cargo test -j4 -p factory-core board` and `cargo test -j4 -p factory-engine --test task_carry`. Expected: compile errors for the missing fields.

- [ ] **Step 3: Implement.** In `finish_agent`, look up the previous total in the job's `usage.jsonl` by `spec.resume` before `log_usage` appends the new line. `used_tokens` is `!run.usage.is_zero()`. Both job fields use `#[serde(default, skip_serializing_if = ...)]`, and sums saturate. `log_usage` adds the three fields to the value `usage_line` returns, so `spec_check.rs` needs no change.

- [ ] **Step 4: Run** `cargo test -j4 -p factory-core` and `cargo test -j4 -p factory-engine`. Expected: PASS.

### Task 3: Show it on the card

**Files:**
- Modify: `dashboard/src/model.rs`, `dashboard/src/state.rs`, `dashboard/static/board.js`, `dashboard/static/dashboard.css`, `docs/reference/software-factory.md`
- Test: the test modules in `dashboard/src`, and `dashboard/tests/board.test.js`

**Interfaces:**
- Consumes: the board fields `cost_micro_usd`, `cost_unpriced_runs` and `tokens.{input, cache_creation, output, cache_read}`.
- Produces, in `token_view` of `/api/state`:

```rust
/// The board's four counters, `None` when the board gave only a total.
pub counters: Option<Counters>, // { input, cache_creation, output, cache_read }, all u64
pub cost_micro_usd: Option<u64>,
pub cost_partial: bool, // True when `cost_unpriced_runs` is above zero.
```

- [ ] **Step 1: Write the failing tests.**

In `state.rs`:
  - `the_token_view_carries_counters_and_cost`: a board job with all four counters, `cost_micro_usd: 4210000` and `cost_unpriced_runs: 1` gives those counters, `Some(4_210_000)` and `cost_partial == true`.
  - `a_bad_cost_value_is_dropped`: `"cost_micro_usd":"x"` gives a job that loads, with `None`.
  - `a_live_view_keeps_the_boards_counters_and_cost`: when an agent event is ahead of the board, `weighted` is the live figure and the counters and cost are the board's.

In `board.test.js`, with `token_view` of `weighted: 1020000, budget: 3000000, fraction: 0.34, counters: { input: 182, cache_creation: 381852, output: 74980, cache_read: 5677091 }, cost_micro_usd: 4210000, cost_partial: false`:
  - the HTML contains `cache read 5.7M (94%) · cache write 382K · output 75K` and `~$4.21`, and not `partial`;
  - `cost_partial: true` gives `~$4.21 (partial)`;
  - `cost_micro_usd: 4000` gives `<$0.01` (escaped as `&lt;$0.01`);
  - `cost_micro_usd: null` gives no `$`;
  - `counters: null` gives no `cache read`;
  - all four counters zero gives no `cache read` and no `NaN`;
  - the tooltip contains `Claude Code's estimate, not a bill` (escaped as the file escapes it) when a cost is shown, and `finished runs only` when `live` is true.

- [ ] **Step 2: Run** `cargo test -j4 --manifest-path dashboard/Cargo.toml` and `node --test dashboard/tests/*.test.js`. Expected: FAIL.

- [ ] **Step 3: Implement.** The percentage is `cache_read / (input + cache_creation + cache_read)`, rounded. Token figures use `formatTokens`. The cost sits in the text line in a `tokens-cost` span, and the cache line is a `tokens-cache` element under the bar. Style both in `dashboard.css` with the muted text colour the card already uses, and set no inline style. In `software-factory.md`, extend the bullet that starts "The server reads the board's four token counters" with the cache line, the cost, when it is partial, and that it is an estimate.

- [ ] **Step 4: Run** both commands again, then `cargo clippy -j4 --manifest-path dashboard/Cargo.toml --all-targets -- -D warnings` and `cargo fmt --manifest-path dashboard/Cargo.toml -- --check`. Expected: PASS.
