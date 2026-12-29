# Job Cost Dashboard Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
> **Spec:** docs/superpowers/specs/2026-12-29-job-cost-dashboard-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** Show in the cost dialog what a job cost, how that compares with similar jobs, and where it went.

**Commit:** feat(dashboard): compare a job's cost with others

**Architecture:** `load_cost` adds the job's summary, its failed gates and the medians over peer jobs to the cost reply. The dialog draws them around the existing chart.

**Tech Stack:** Rust (dashboard), React 19, Tailwind v4, Vitest, Playwright.

## Global Constraints

- No new dependency, read only, and `default-src 'self'` stays.
- Figures remain estimates from list prices and say so.
- Every new reply field is optional to the page.
- Run `bun` with `--cwd dashboardv1` and never an absolute `--cwd` path. Fix formatting with `bun run --cwd dashboardv1 lint --write`.

## Review Focus

1. A job with 0 changed lines: it compares with all peers and no range is shown. `a_job_with_no_changed_lines_uses_all_peers` (Task 2).
2. A peer whose log is a link out of the jobs folder: it is not a peer. `a_linked_log_is_no_peer` (Task 2).
3. A role that never ran, such as no security review: its cost reads `$0.00`, not `not recorded`. `a_role_that_never_ran_costs_zero` (Task 1).
4. This job has no priced run: the table still shows and no ratio appears. `an_unpriced_job_has_no_ratio` (Task 3).
5. A setback detail with markup: it shows as text. `markup_in_a_setback_is_shown_as_text` (Task 3).

## File Structure

| File | Responsibility |
|---|---|
| `dashboard/src/job_cost.rs` | Run fields, summary, setbacks, peers |
| `dashboard/src/gates.rs` | Makes its line reader visible to the crate |
| `dashboardv1/src/lib/job-cost.ts` | Comparison rows, ratio and sentences |
| `dashboardv1/src/features/job-cost/CostCompare.tsx` (new) | Header ratio and comparison table |
| `dashboardv1/src/features/job-cost/CostRuns.tsx` (new) | Run table and setbacks |
| `dashboardv1/src/features/job-cost/JobCostDialog.tsx` | Puts them around the chart |

---

### Task 1: One job's runs, summary and setbacks

**Files:**
- Modify: `dashboard/src/job_cost.rs`, `dashboard/src/gates.rs`

**Interfaces:**
- Produces: `RunView` gets `secs`, `turns`, `start_ctx`, `end_ctx: Option<u64>`, `resumed: Option<bool>`, `stop: Option<String>`. `pub struct Summary { lines: Option<u64>, runs: u64, rounds: u64, turns: Option<u64>, secs: Option<u64>, builder_micro_usd, reviewer_micro_usd, security_micro_usd, total_micro_usd: Option<u64> }` and `pub struct Setback { gate: String, round: u32, detail: String }`. `CostView` gets `summary: Summary` and `setbacks: Vec<Setback>`. In `gates.rs`, `read_tail` and `parse_lines` become `pub(crate)`.

- [ ] **Step 1: Read** `dashboard/src/job_cost.rs` with its tests, `gates.rs`, and the `Fx` fixture in `dashboard/src/changes.rs`.

- [ ] **Step 2: Write the failing tests** in `job_cost.rs`:

```rust
#[test]
fn run_fields_are_read_and_absent_ones_are_null() {
    let full = one(r#""secs":132,"turns":21,"start_ctx":64399,"end_ctx":84853,"resumed":true,"stop":"done""#);
    assert_eq!((full.secs, full.turns), (Some(132), Some(21)));
    assert_eq!((full.start_ctx, full.end_ctx), (Some(64399), Some(84853)));
    assert_eq!((full.resumed, full.stop.as_deref()), (Some(true), Some("done")));
    let bare = one(r#""output":1"#);
    assert_eq!((bare.secs, bare.turns, bare.resumed, bare.stop), (None, None, None, None));
}
```

| Test | Input | Assert |
|---|---|---|
| `the_summary_sums_runs_and_rounds` | two builder lines of round 1 and 2 with `secs` 10 and 20, `turns` 3 and 4; one reviewer line | `runs` 3, `rounds` 2, `secs` `Some(30)`, `turns` `Some(7)`, role costs equal the sums of their runs, `total_micro_usd` equals the view's |
| `a_sum_with_no_figures_is_null` | lines without `secs` and `turns` | both `None` |
| `a_role_that_never_ran_costs_zero` | builder lines only | `security_micro_usd == Some(0)` |
| `lines_come_from_the_last_diff_cap` | job folder with `gates.jsonl` details `953 / 4000 lines` then `1073 / 4000 lines` | `lines == Some(1073)`; without the file `None` |
| `failed_gates_are_setbacks_in_order` | 25 `fail` lines and one `pass`, the first detail 400 `é` | 20 setbacks, the oldest first, the first detail has 300 characters |

The file tests build a temporary state folder and board as `Fx` in `changes.rs` does, and call `load_cost`.

- [ ] **Step 3: Run** `cargo test -j4 --manifest-path dashboard/Cargo.toml job_cost`. Expected: compile failure, `no field 'secs' on type 'RunView'`.

- [ ] **Step 4: Implement.** `cost_view` fills the run fields and the summary except `lines`. `load_cost` fills `lines` and `setbacks` from `gates.jsonl` through `job_file`. A role cost is `Some(0)` when the role never ran and `None` when it ran only without a price. `stop` is kept as written.

- [ ] **Step 5: Run** `cargo test -j4 --manifest-path dashboard/Cargo.toml`. Expected: PASS, six new tests.

### Task 2: The typical job

**Files:**
- Modify: `dashboard/src/job_cost.rs`

**Interfaces:**
- Consumes: `Summary` from Task 1.
- Produces: `pub struct Typical { jobs: u64, min_lines: Option<u64>, max_lines: Option<u64>, #[serde(flatten)] summary: Summary }` and `CostView.typical: Option<Typical>`, serialized as `null` when absent. `fn median(values: Vec<u64>) -> Option<u64>`.

- [ ] **Step 1: Read** `load_cost` and the board types in `dashboard/src/model.rs`.

- [ ] **Step 2: Write the failing tests**, with a fixture that adds a board job with a stage, a usage log and a changed-line count:

```rust
#[test]
fn peers_of_similar_size_are_preferred() {
    let fx = CostFx::new();
    fx.job("1", "review", Some(1000), 100);
    for (id, lines) in [("2", 500), ("3", 900), ("4", 1000), ("5", 1100), ("6", 2000)] {
        fx.job(id, "merged", Some(lines), 10);
    }
    fx.job("7", "merged", Some(9000), 999);
    let typical = fx.load("1").typical.expect("typical");
    assert_eq!((typical.jobs, typical.min_lines, typical.max_lines), (5, Some(500), Some(2000)));
    assert_eq!(typical.summary.lines, Some(1000));
}
```

The last argument of `job` is the output token count of its one builder run.

| Test | Setup | Assert |
|---|---|---|
| `too_few_of_similar_size_uses_all_peers` | 4 similar and 3 large merged peers | `jobs` 7, both bounds `None` |
| `fewer_than_five_peers_is_no_typical` | 4 merged peers | `typical` is `None` |
| `unmerged_unpriced_and_logless_jobs_are_no_peers` | 5 good peers plus one of each | `jobs` 5 |
| `a_job_with_no_changed_lines_uses_all_peers` | this job has 0 lines | bounds `None` |
| `a_linked_log_is_no_peer` (`#[cfg(unix)]`) | one peer's log is a symlink to a file outside the jobs folder | that peer is not counted |
| `the_median_of_an_even_count_is_the_middle_mean` | `median(vec![1, 4, 10, 100])` | `Some(7)`; empty is `None` |

- [ ] **Step 3: Run** `cargo test -j4 --manifest-path dashboard/Cargo.toml job_cost`. Expected: compile failure, `no field 'typical'`.

- [ ] **Step 4: Implement** in `load_cost`: a peer is another board job with stage `merged` whose log is read, has runs and has `unpriced == 0`. With this job's `lines > 0`, take peers from `lines.div_ceil(2)` to `lines * 2`; use them when there are at least 5, else all peers. Each field is the median of the peers that have it.

- [ ] **Step 5: Run** `cargo test -j4 --manifest-path dashboard/Cargo.toml`, `cargo clippy -j4 --manifest-path dashboard/Cargo.toml --all-targets -- -D warnings` and `cargo fmt --manifest-path dashboard/Cargo.toml -- --check`. Expected: PASS, seven new tests.

### Task 3: The dialog

**Files:**
- Create: `dashboardv1/src/features/job-cost/CostCompare.tsx`, `CostRuns.tsx`
- Modify: `JobCostDialog.tsx`, `dashboardv1/src/lib/job-cost.ts`, `dashboardv1/src/api/schemas.ts`, `types.ts`, `docs/reference/software-factory.md`
- Test: `dashboardv1/tests/job-cost.spec.ts`, `tests/job-cost-dialog.spec.tsx`, `tests/e2e/job-cost.e2e.ts`

**Interfaces:**
- Consumes: the JSON of Tasks 1 and 2.
- Produces: `compareRows(cost: JobCost): { label: string; job: string; typical: string | null }[]`, `costRatio(cost: JobCost): { text: string; high: boolean } | null`, `comparedWith(cost: JobCost): string`.

- [ ] **Step 1: Read** the dialog, `lib/job-cost.ts`, the three test files and spec section 3.

- [ ] **Step 2: Write the failing tests.** In `job-cost.spec.ts`:

```ts
it("the_ratio_is_marked_from_one_and_a_half", () => {
  const cost = (total: number, typical: number) =>
    jobCostSchema.parse({ total_micro_usd: total, typical: { jobs: 5, total_micro_usd: typical } });
  expect(costRatio(cost(1_400_000, 1_000_000))).toEqual({ text: "1.4x the typical $1.00", high: false });
  expect(costRatio(cost(1_500_000, 1_000_000))?.high).toBe(true);
  expect(costRatio(cost(1_500_000, 0))).toBeNull();
});
```

| Test | Input | Assert |
|---|---|---|
| `the_comparison_is_named` | bounds 500 and 2000 with 18 jobs; no bounds with 120; `typical` null | `Compared with 18 merged jobs of 500 to 2,000 changed lines`, `Compared with all 120 merged jobs`, `Not enough finished jobs to compare yet` |
| `rows_show_not_recorded` | summary with `secs: null`, no typical | `Agent time` reads `not recorded`, every `typical` is `null` |
| `the_dialog_shows_the_comparison` (dialog spec) | `JOB_144` plus `summary` and `typical` | the ratio, the sentence and a row `Changed lines` |
| `every_run_is_listed` | same, with `secs`, `turns`, `stop: "failed"` on one run | 8 data rows in the table `Runs`, and `failed` shown once |
| `setbacks_are_listed` | one setback | `review`, `round 1` and its detail under `Sent back` |
| `markup_in_a_setback_is_shown_as_text` | detail `<img src=x>` | the text is found and no `img` exists |
| `an_unpriced_job_has_no_ratio` | total 0, every `micro_usd` null | no `the typical`, the table is shown |
| `an_old_reply_shows_what_it_did` | `JOB_144` unchanged | `$2.93 estimated`, no comparison table, no `Sent back` |

- [ ] **Step 3: Run** `bun run --cwd dashboardv1 test tests/job-cost`. Expected: the new tests fail.

- [ ] **Step 4: Implement** from spec section 3. Rows in order: Changed lines, Agent runs, Review rounds, Turns, Agent time, Builder, Code review, Security review. Time reads `N s` under a minute, else `N min`. The dialog is `max-w-4xl` and scrolls as one, so the chart loses its own `max-h`. The run table has the accessible name `Runs` and scrolls sideways inside itself on a narrow screen. Update the cost dialog sentence in `docs/reference/software-factory.md`.

- [ ] **Step 5: Update** `tests/e2e/job-cost.e2e.ts`: assert the comparison sentence and the `Runs` table in light and dark with no policy violation, and keep the phone width test passing.

- [ ] **Step 6: Run** `bun run --cwd dashboardv1 test`, `typecheck`, `lint` and `build`. Expected: all pass.

Next plan: none
