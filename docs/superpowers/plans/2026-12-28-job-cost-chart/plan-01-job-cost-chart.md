# Job cost chart in a dialog

> **Spec:** docs/superpowers/specs/2026-12-28-job-cost-chart-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A Cost button on each started job card opens a dialog with a shadcn chart of the job's estimated dollars by run, by role and by token type.

**Commit:** feat(dashboard): show the cost of a job as a chart

**Architecture:** The dashboard server gets a read-only cost route beside the park route. It reads the job's `usage.jsonl`, prices each run from one price list and returns runs with micro-dollars per token type. The React page fetches it when the dialog opens, groups the runs in pure functions and draws them with shadcn's chart component on Recharts.

**Tech Stack:** Rust (`serde_json`, `tiny_http`), React 19, Recharts 3.11.3, zod, Vitest, Playwright, Bun.

## Global Constraints

- `dashboard/` is its own workspace: `cargo test -j4 --manifest-path dashboard/Cargo.toml <filter>`. Never `--workspace`, `--all` or `CARGO_TARGET_DIR`.
- Run frontend scripts as `bun run --cwd dashboardv1 <script>`. Never npm or Yarn.
- `recharts` is pinned to exactly `3.11.3`. It is the only new dependency. No new Rust dependency.
- The CSP in `dashboard/src/server.rs` does not change. No `<style>` element and no `dangerouslySetInnerHTML`.
- Colours come only from the tokens in `dashboardv1/src/styles/tokens.css`. That file and `index.css` do not change.
- `dashboard/static/`, `crates/`, the board JSON and `usage.jsonl` do not change.
- Money is whole micro-dollars (`u64`) in Rust and in the reply. Only the page formats it as dollars.
- The reply never holds a path, a session id or the API token.
- No unwrap in production Rust. Comments are short full sentences that end with a period. No emojis.
- The chart is never shown as a table.

## Review Focus

1. A job id whose folder or log is a symlink out of the jobs folder. The user expects "not found", never another file's content. Pinned by `a_symlinked_usage_file_outside_the_jobs_folder_is_not_found`.
2. A log cut in the middle of its last line, because an agent is finishing while the dialog loads. The user expects the other runs and a skipped count. Pinned by `a_cut_last_line_is_skipped_and_counted`.
3. A job where no run has a known price, such as a Codex job. The user expects "no price", never "$0.00". Pinned by `a_job_without_any_price_shows_no_total`.
4. A cost far below one cent, such as plain input tokens. The user expects "under $0.01", never "$0.00". Pinned by `a_tiny_cost_is_not_shown_as_zero`.
5. The dialog is opened for one job, closed, and opened for another. The user expects the second job's figures and the By run view. Pinned by `opening_another_job_shows_its_own_cost`.

## File Structure

| File | Responsibility |
|---|---|
| `dashboard/src/job_cost.rs` (new) | price list, parsing of `usage.jsonl`, the cost view |
| `dashboard/src/park.rs` | the shared safe lookup of a file in a job folder |
| `dashboard/src/server.rs`, `home_mode.rs`, `main.rs` | the route in both modes, the module line |
| `dashboardv1/src/api/schemas.ts`, `types.ts`, `client.ts`, `hooks.ts` | the reply type and the query |
| `dashboardv1/src/lib/job-cost.ts` (new) | dollar text and the bars of the three views |
| `dashboardv1/src/ui/chart.tsx` (new) | shadcn's chart component without its style element |
| `dashboardv1/src/features/job-cost/JobCostDialog.tsx`, `CostChart.tsx` (new) | the dialog with its states, and the bar chart |
| `dashboardv1/src/features/cards/JobCard.tsx`, `board/Board.tsx`, `board/Column.tsx`, `App.tsx` | the button and its wiring |
| `dashboard/tests/seed-demo.sh`, `dashboardv1/tests/e2e/job-cost.e2e.ts` (new) | demo data and the browser check |
| `docs/reference/software-factory.md`, `dashboard/README.md` | docs |

---

### Task 1: Cost route in the server

**Files:**
- Create: `dashboard/src/job_cost.rs`
- Modify: `dashboard/src/park.rs`, `server.rs`, `home_mode.rs`, `main.rs`
- Test: the `tests` modules of `job_cost.rs`, `park.rs`, `server.rs` and `home_mode.rs`

**Interfaces:**
- Produces in `park.rs`: `pub enum JobFile { Unknown, Missing, Found(PathBuf) }` and `pub fn job_file(paths: &Paths, board: &Board, id: &str, name: &str) -> JobFile`. `Unknown` is a bad id, a job not on the board, an unsafe `dir`, or a file that resolves outside `paths.sdd`. `Missing` is a known job without the file, including a job whose folder does not exist yet. `load_park` uses it and keeps its behaviour: both cases are `ParkReply::NotFound`.
- Produces in `job_cost.rs`: `pub fn cost_view(text: &str) -> CostView` and `pub fn load_cost(paths: &Paths, board: &Board, id: &str) -> Option<CostView>`, `None` only for `JobFile::Unknown`. `Missing` gives an empty view.
- Produces the reply of `GET /api/jobs/<id>/cost` (root mode) and `GET /api/projects/<p>/jobs/<id>/cost` (home mode), snake_case like the state reply:

```rust
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct CostView {
    pub runs: Vec<RunView>,
    pub total_micro_usd: u64, // Sum over the priced runs.
    pub unpriced: u32,        // Runs with no known price.
    pub approximate: u32,     // Priced runs whose figure is approximate.
    pub skipped: u32,         // Unreadable lines.
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct RunView {
    pub role: String,
    pub round: u64,
    pub provider: String,
    pub model: String,
    pub tokens: Split,
    pub micro_usd: Option<Split>, // `None` without a known price.
    pub approximate: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
pub struct Split {
    pub input: u64,
    pub cache_write: u64,
    pub cache_read: u64,
    pub output: u64,
}
```

**Prices**, in micro-dollars per million tokens, one `const` table with a comment that names the source (Anthropic pricing page, 2026-12-28):

| Models | input | cache write 5m | cache write 1h | cache read | output |
|---|---|---|---|---|---|
| `claude-sonnet-5-5`, `claude-sonnet-5-6`, `sonnet` | 2_000_000 | 2_500_000 | 4_000_000 | 100_000 | 10_000_000 |
| `claude-opus-5-5`, `claude-opus-5-6` | 4_000_000 | 5_000_000 | 8_000_000 | 200_000 | 20_000_000 |

**Rules:**
- One amount is `(tokens * price + 500_000) / 1_000_000`, computed in `u128`. The two cache write amounts are rounded apart and then added.
- 1 hour tokens are `min(cache_creation_1h, cache_creation)`, 0 when the field is absent.
- A run is priced only when its provider is `claude`. A missing provider means `claude`, a round of 0 or none becomes 1, a missing role or model becomes `""`.
- A run is approximate when it is priced and its model is `sonnet` or its `usage_v` is below 2 or absent.
- A line is skipped when it is not a JSON object, or when `input`, `cache_creation`, `cache_creation_1h`, `cache_read`, `output`, `usage_v` or `round` is present, not null and not a non-negative integer. Blank lines are ignored.

- [ ] **Step 1: Write the failing tests** in `job_cost.rs`. The fixture is the real log of job 144, cut to the fields that count:

```rust
/// (role, round, model, input, cache_creation, cache_read, output), and the cost in micro-dollars.
const JOB_144: [(&str, u64, &str, u64, u64, u64, u64, u64); 8] = [
    ("builder", 1, "claude-sonnet-5-5", 52, 77_989, 1_621_813, 21_760, 574_858),
    ("builder", 1, "claude-sonnet-5-5", 76, 57_521, 4_275_573, 20_977, 781_282),
    ("builder", 1, "claude-sonnet-5-5", 34, 53_531, 793_646, 13_809, 351_351),
    ("reviewer", 1, "claude-opus-5-5", 20, 63_900, 439_086, 6_636, 540_117),
    ("security-review", 1, "claude-opus-5-5", 8, 49_906, 106_262, 4_480, 360_414),
    ("builder", 2, "claude-sonnet-5-5", 22, 20_139, 733_313, 5_855, 182_273),
    ("reviewer", 2, "claude-sonnet-5-5", 4, 23_165, 14_161, 1_022, 69_557),
    ("security-review", 2, "claude-sonnet-5-5", 4, 22_855, 13_851, 825, 66_781),
];
```

| Test | Asserts |
|---|---|
| `job_144_costs_what_the_price_list_says` | each run's four amounts add up to its last column, `total_micro_usd == 2_926_633`, runs keep log order, `unpriced`, `approximate` and `skipped` are 0 |
| `one_hour_cache_writes_use_their_own_price` | Sonnet 5.5, `cache_creation` 1_000_000, `cache_creation_1h` 400_000 gives `cache_write == 3_100_000` |
| `more_one_hour_tokens_than_writes_are_clamped` | `cache_creation` 10, `cache_creation_1h` 1_000_000 gives `cache_write == 40` |
| `a_run_without_a_known_price_has_no_cost` | model `gpt-x`, and provider `codex` with model `claude-opus-5-5`: `micro_usd` is `None`, `unpriced == 2`, `total_micro_usd == 0`, tokens still present |
| `the_sonnet_alias_and_old_output_counts_are_approximate` | `sonnet` with `usage_v` 4, and `claude-sonnet-5-5` with `usage_v` 1: `approximate == 2`, both priced |
| `a_cut_last_line_is_skipped_and_counted` | one good line, then `{"role":"buil`: one run, `skipped == 1` |
| `a_line_with_a_bad_count_is_skipped` | `"output":"12"` and `"input":-1`: no runs, `skipped == 2` |
| `huge_counts_do_not_overflow` | every count `u64::MAX`: no panic, amounts and total saturate at `u64::MAX` |

- [ ] **Step 2: Write the failing lookup and route tests**

| Test | File | Asserts |
|---|---|---|
| `job_file_tells_unknown_from_missing` | `park.rs` | ids `zz`, `999` and dir `../x` give `Unknown`, a known job without the file gives `Missing` |
| `a_symlinked_usage_file_outside_the_jobs_folder_is_not_found` | `park.rs`, `#[cfg(unix)]` | `usage.jsonl` linked to a file outside `sdd` gives `Unknown` |
| `the_cost_route_answers_in_root_mode` | `server.rs` | 200 with one run, 200 with `"runs":[]` without a log, 404 for an unknown id, 405 for `POST` |
| `the_cost_route_reads_the_job_folder` | `home_mode.rs` | the same in home mode through `setup()`, 404 for project `nope` and id `zz`, and the reply has neither `TOKEN` nor the repo path |

- [ ] **Step 3: Run** `cargo test -j4 --manifest-path dashboard/Cargo.toml cost`. Expected: FAIL to compile, `job_cost` has no `cost_view`.
- [ ] **Step 4: Implement** `job_file`, `job_cost.rs` and `pub fn api_cost(paths: &Paths, id: &str) -> Reply` in `server.rs`, modelled on `api_park`. The 404 text is `no such job`. In home mode, a project without paths gives the same 404. Match `[_, "jobs", id, "cost"] if valid_job_id(id)` beside the park arm.
- [ ] **Step 5: Run** `cargo test -j4 --manifest-path dashboard/Cargo.toml`, `cargo fmt --manifest-path dashboard/Cargo.toml` and `cargo clippy -j4 --manifest-path dashboard/Cargo.toml --all-targets -- -D warnings`. Expected: all pass, the park tests unchanged.

### Task 2: Cost data and bars in the page

**Files:**
- Create: `dashboardv1/src/lib/job-cost.ts`
- Modify: `dashboardv1/src/api/schemas.ts`, `types.ts`, `client.ts`, `hooks.ts`
- Test: `dashboardv1/tests/job-cost.spec.ts` (new), `dashboardv1/tests/api.spec.ts`

**Interfaces:**
- Consumes: the reply of the cost route: `{ runs: { role, round, provider, model, tokens, micro_usd, approximate }[], total_micro_usd, unpriced, approximate, skipped }`, where `tokens` and `micro_usd` are `{ input, cache_write, cache_read, output }` and `micro_usd` can be null.
- Produces: `jobCostSchema`, `type JobCost = z.output<typeof jobCostSchema>`, `fetchJobCost(mode: Mode, project: string | null, id: string): Promise<JobCost>` and `useJobCost(project: string | null, id: string)`. The query key is `["job-cost", mode, project, id]`, with the options of `usePark` plus `staleTime: 0`. A 404 is an error here, unlike park. A `micro_usd` that does not parse becomes null.
- Produces in `lib/job-cost.ts`:

```ts
export type CostView = "run" | "role" | "type";
export type CostBar = {
  key: string; // Unique in its view.
  label: string; // The axis text.
  micro: number | null; // Null when no run in the bar has a price.
  text: string; // The figure at the end of the bar.
  color: string; // A theme token, such as "var(--primary)".
  detail: string[]; // The hover lines.
};
export function formatUsd(micro: number): string;
export function costBars(cost: JobCost, view: CostView): CostBar[];
export function costTotal(cost: JobCost): string;
export function costNotes(cost: JobCost, live: boolean): string[];
```

**Rules:**
- `formatUsd`: two decimals with a thousands comma. 0 is `$0.00`, and above 0 but below 5_000 is `under $0.01`.
- `run` view: log order, key `run-<n>`, label `<n> R<round> <role>`. An empty role is `agent`, and `security-review` reads `security`. Text is the dollars, or `no price`. An approximate figure starts with `~`.
- `role` view: one bar per role in order of first use, with text such as `$1.89 (65%)`. The share is of `total_micro_usd`, rounded. A role with some unpriced runs starts with `at least `. A role with only unpriced runs has `micro` null and text `no price`.
- `type` view: always `Cache write`, `Cache read`, `Output`, `Input` in that order, with the same share text, summed over priced runs. With no priced run it returns `[]`.
- `detail`: the model first in the `run` view, `<n> runs` in the `role` view, then `cache write`, `cache read`, `output` and `input` with `formatTokens` figures. In the `type` view it is only that type's tokens.
- Colours: builder and Cache write `var(--primary)`, reviewer and Cache read `var(--muted-foreground)`, security-review and Output `var(--attention)`, everything else `var(--input)`.
- `costTotal`: `$2.93 estimated`, or `at least $2.93 estimated` with unpriced runs, or `No price for this job` when every run is unpriced.
- `costNotes`, in this order and only when they apply:
  1. `An estimate from list prices, not a bill.` (always)
  2. `The agent that is running is not counted yet.` (when `live`)
  3. `<n> run(s) have no known price.`
  4. `<n> run(s) are approximate, because the log lacks the exact model or output count.`
  5. `<n> log line(s) could not be read.`

  Notes 3 to 5 use the right singular and plural: `1 run has`, `2 runs have`, `1 run is`, `1 log line`.

- [ ] **Step 1: Write the failing tests.** `job-cost.spec.ts` builds the eight runs of job 144 as the server returns them:

```ts
// role, round, model, [input, cache_write, cache_read, output] in tokens, the same in micro-dollars.
const RUNS = [
  ["builder", 1, "claude-sonnet-5-5", [52, 77989, 1621813, 21760], [104, 194973, 162181, 217600]],
  ["builder", 1, "claude-sonnet-5-5", [76, 57521, 4275573, 20977], [152, 143803, 427557, 209770]],
  ["builder", 1, "claude-sonnet-5-5", [34, 53531, 793646, 13809], [68, 133828, 79365, 138090]],
  ["reviewer", 1, "claude-opus-5-5", [20, 63900, 439086, 6636], [80, 319500, 87817, 132720]],
  ["security-review", 1, "claude-opus-5-5", [8, 49906, 106262, 4480], [32, 249530, 21252, 89600]],
  ["builder", 2, "claude-sonnet-5-5", [22, 20139, 733313, 5855], [44, 50348, 73331, 58550]],
  ["reviewer", 2, "claude-sonnet-5-5", [4, 23165, 14161, 1022], [8, 57913, 1416, 10220]],
  ["security-review", 2, "claude-sonnet-5-5", [4, 22855, 13851, 825], [8, 57138, 1385, 8250]],
] as const;
```

| Test | Asserts |
|---|---|
| `runs_are_bars_in_log_order` | 8 bars, first label `1 R1 builder` with `$0.57`, second `$0.78`, fifth label `5 R1 security` |
| `roles_add_up_with_their_share` | texts `$1.89 (65%)`, `$0.61 (21%)`, `$0.43 (15%)` |
| `token_types_add_up_with_their_share` | texts `$1.21 (41%)`, `$0.85 (29%)`, `$0.86 (30%)`, `under $0.01 (0%)` |
| `the_total_is_an_estimate` | `$2.93 estimated` |
| `an_unpriced_run_makes_the_total_a_minimum` | one run with `micro_usd: null` added and `unpriced: 1`: total `at least $2.93 estimated`, bar text `no price`, its role text starts with `at least ` |
| `a_job_without_any_price_shows_no_total` | `No price for this job`, `type` view is `[]` |
| `a_tiny_cost_is_not_shown_as_zero` | `formatUsd(496)` is `under $0.01`, `formatUsd(0)` is `$0.00`, `formatUsd(1234560000)` is `$1,234.56` |
| `approximate_figures_are_marked` | an approximate run's text starts with `~`, and note 4 is present |
| `notes_appear_only_when_they_apply` | only note 1 for job 144, and notes 1, 2, 5 with `live` and `skipped: 1`, with the text `1 log line could not be read.` |

  In `api.spec.ts`: `fetch_job_cost_uses_the_mode_path` (`api/jobs/144/cost` and `api/projects/alpha/jobs/144/cost`), `a_missing_job_is_an_error`, and `a_bad_micro_usd_becomes_null`.

- [ ] **Step 2: Run** `bun run --cwd dashboardv1 test job-cost api`. Expected: FAIL, no module `@/lib/job-cost`.
- [ ] **Step 3: Implement** the schema, client, hook and `lib/job-cost.ts`.
- [ ] **Step 4: Run** `bun run --cwd dashboardv1 test job-cost api`, `bun run --cwd dashboardv1 typecheck` and `bun run --cwd dashboardv1 lint`. Expected: PASS.

### Task 3: Cost button, dialog and chart

**Files:**
- Create: `dashboardv1/src/ui/chart.tsx`, `dashboardv1/src/features/job-cost/JobCostDialog.tsx`, `CostChart.tsx`
- Modify: `dashboardv1/package.json`, `bun.lock`, `src/features/cards/JobCard.tsx`, `src/features/board/Board.tsx`, `Column.tsx`, `src/App.tsx`
- Test: `dashboardv1/tests/job-cost-dialog.spec.tsx` (new), `tests/cards/job-card.spec.tsx`, and the `<JobCard>` and `<Board>` calls in `tests/board/board.spec.tsx` and `tests/cards/facts-warning.spec.tsx`

**Interfaces:**
- Consumes: `useJobCost(project, id)`, `costBars`, `costTotal`, `costNotes`, `CostBar`, `CostView`, and the existing `Dialog`, `Tabs`, `TabsList`, `TabsTrigger` and `Button`.
- Produces: `<JobCostDialog project={string | null} jobId={string} live={boolean} onClose={() => void} />`, `<CostChart bars={CostBar[]} label={string} />`, and a required prop `onCost: (jobId: string) => void` on `Board`, `Column` and `JobCard`.

**The chart component:** run `bun add --cwd dashboardv1 --exact recharts@3.11.3`, then add shadcn's `chart` for the `new-york` style to `src/ui/chart.tsx`. Then:
- Delete `ChartStyle` and `THEMES`. `ChartContainer` sets `--color-<key>` for each config entry through its `style` prop.
- `package.json` keeps `recharts` at `3.11.3`, and no other dependency or file changes. Undo anything else the shadcn command touched, `index.css` included.

**The chart:** a Recharts `BarChart` with `layout="vertical"`, the label on a category `YAxis`, a hidden number `XAxis` from 0, no grid, `isAnimationActive={false}`, one `Cell` colour per bar and `text` in a `LabelList` right of the bar. It is 28 px high per bar plus 16. A null `micro` draws a zero-length bar with its text. The tooltip shows the label and `detail`. Recharts' `accessibilityLayer` stays on, so the arrow keys move between bars. Beside the drawing sits an `sr-only` list with one item per bar, `<label>: <text>`, and the drawing is wrapped in an element with `role="figure"` and `aria-label={label}`.

**The dialog:** title `Job <id> cost`, `max-w-2xl`, the total under the title, tabs `By run`, `By role` and `By token type`, the chart in a `max-h-[60vh] overflow-auto` box, then the notes in muted text. Follow the `frontend-design` skill within the existing theme. The states:

| State | Text |
|---|---|
| loading | `Loading the cost...` |
| error | the error message, and a `Try again` button that refetches |
| no runs | `No agent runs recorded for this job yet.`, with no tabs and no total |
| no priced run, `By token type` | `No price for this job.` in place of the chart |

**The button:** label `Cost`, `aria-label` `Cost of job <id>`, `size="xs" variant="outline"`, right after `TokenBar`, only when `started`. It shows in root mode too, because it does not depend on `onAction`. In `App`, `costId` uses `useLocalState` like `parkId`, the dialog has `key={costId}`, and `live` is the job's `token_view?.live === true`.

- [ ] **Step 1: Write the failing tests** in `job-cost-dialog.spec.tsx`, with the fetch stub pattern of `park-dialog.spec.tsx` and the eight job 144 runs:

| Test | Asserts |
|---|---|
| `the_dialog_opens_on_the_runs` | `$2.93 estimated`, tab `By run` selected, 8 list items, the first `1 R1 builder: $0.57` |
| `the_tabs_switch_the_view` | `By role` shows `builder: $1.89 (65%)`, `By token type` shows `Cache write: $1.21 (41%)` |
| `it_never_renders_a_table_or_a_style_element` | no `table` and no `style` element inside the dialog |
| `a_job_without_runs_says_so` | the no runs text, no tab |
| `a_failed_load_can_be_tried_again` | a 500, then a 200: `Try again` leads to `$2.93 estimated` |
| `a_running_agent_is_noted` | `live` shows note 2 |
| `opening_another_job_shows_its_own_cost` | rerender with another `key` and `jobId` after choosing `By role`: the new total, and `By run` selected |

  In `job-card.spec.tsx`: `the_cost_button_opens_the_job` (calls `onCost` with `001`), `a_job_that_has_not_started_has_no_cost_button` (stage `spec`), and `the_cost_button_shows_without_actions` (no `onAction`).

- [ ] **Step 2: Run** `bun run --cwd dashboardv1 test job-cost-dialog job-card`. Expected: FAIL, no module `JobCostDialog`.
- [ ] **Step 3: Implement** the chart component, `CostChart`, `JobCostDialog`, the button and the wiring.
- [ ] **Step 4: Run** `bun run --cwd dashboardv1 test`, `typecheck`, `lint` and `build`. Expected: PASS.

### Task 4: Browser check and docs

**Files:**
- Create: `dashboardv1/tests/e2e/job-cost.e2e.ts`
- Modify: `dashboard/tests/seed-demo.sh`, `dashboard/README.md`, `docs/reference/software-factory.md`

**Interfaces:**
- Consumes: `startDashboard({ frontend: "v1", home: true })`, the button name `Cost of job 003`, and the violation listener pattern of `policy.e2e.ts`.

- [ ] **Step 1: Add demo data.** `seed-demo.sh` writes `usage.jsonl` into `$sdd/2026-10-13-003-demo/` with the eight job 144 runs, `"job":"003"` and `"usage_v":4`.
- [ ] **Step 2: Write the browser tests**

| Test | Asserts |
|---|---|
| `the_cost_chart_draws_without_csp_violations` | in light and in dark (`page.emulateMedia`): open the dialog, `$2.93 estimated`, 8 `.recharts-bar-rectangle path` elements, the first and fourth have different computed `fill`, neither is `none` nor black, hovering a bar shows `claude-sonnet-5-5`, all three tabs open, and no violation or page error |
| `the_cost_dialog_fits_a_phone` | at 390 px the dialog is no wider than the page, and the page does not scroll sideways |

- [ ] **Step 3: Run** `bun run --cwd dashboardv1 test:e2e`. It builds the page and the server itself. Expected: PASS, the existing policy, parity, token and leak tests included. A CSP violation is fixed in `chart.tsx`, never in the policy.
- [ ] **Step 4: Update the docs.** `dashboard/README.md`: both cost routes in the endpoint table with the reply fields, `usage.jsonl` under "What it reads", job 003's demo cost, and where the price list lives and that it needs an update when prices or models change. `docs/reference/software-factory.md`, section Dashboard: one bullet on the Cost button (React page only), what it counts, and that it is an estimate from list prices.
- [ ] **Step 5: Run** `cargo test -j4 --manifest-path dashboard/Cargo.toml` and `node --test dashboard/tests/*.test.js`. Expected: PASS.

Next plan: none
