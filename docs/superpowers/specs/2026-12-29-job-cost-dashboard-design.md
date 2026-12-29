# Job cost dialog: a small dashboard

**Commit:** feat(dashboard): compare a job's cost with others

## Goal

Let a user see in one dialog what a job cost, how that compares with jobs of a similar size, and where the tokens and time went.

## Overview

The cost dialog shows one total and a bar chart by run, role or token type. It cannot say whether the figure is high, how long the runs took, how large their context grew, or why a job needed a second round. The job folder records all of this.

## Current state

| Piece | Today |
|---|---|
| `dashboard/src/job_cost.rs` | `RunView` keeps role, round, model, tokens and price from `usage.jsonl` |
| `dashboardv1/src/features/job-cost/JobCostDialog.tsx` | Total, three chart tabs, caveats |
| `usage.jsonl` | Also has `secs`, `turns`, `start_ctx`, `end_ctx`, `resumed`, `tasks_done`, `stop` (older lines lack some) |
| `gates.jsonl` | `diff-cap` has the changed lines (`1073 / 4000 lines`), and failed gates say why |

## Non-goals

- Written findings or advice about how to spend less.
- A project-wide cost page, or filters by date.
- Cost per tool call. It is only in the session transcripts.
- Changing what the driver records.

## Design

```
Job 152 cost                                              [x]
$X.XX estimated        1.4x the typical $Y.YY
Compared with 18 merged jobs of 500 to 2,000 changed lines

                 This job    Typical
Changed lines       1,073        940
Agent runs             13          8
Review rounds           2          1
Turns                 120         90
Agent time         16 min     12 min
Builder             $2.10      $1.60
Code review         $0.90      $0.70
Security review     $0.40      $0.35

[ By run | By role | By token type ]   chart, as today
Runs       table
Sent back  failed gates
```

### 1. The reply

`GET .../cost` keeps its fields and gets:

- Each run: `secs`, `turns`, `start_ctx`, `end_ctx`, `resumed`, `stop`, each `null` when the line lacks it.
- `summary`: `{ lines, runs, rounds, turns, secs, builder_micro_usd, reviewer_micro_usd, security_micro_usd, total_micro_usd }`. `lines` is the last `diff-cap` figure, `rounds` the highest round, `secs` and `turns` sums. A value is `null` when nothing records it.
- `typical`: `null`, or `{ jobs, min_lines, max_lines, ...the same fields as summary }`, each field the median over the peers that have it.
- `setbacks`: `[{ gate, round, detail }]` for gate lines with result `fail`, oldest first, at most 20, each detail cut at 300 characters.

### 2. Peers

- A peer is another job with stage `merged`, a usage log, and no unpriced run.
- When this job has a line count and at least 5 peers have between half and double that count, only those are used, and `min_lines` and `max_lines` give the range.
- Otherwise all peers are used and both are `null`.
- Fewer than 5 peers in total: `typical` is `null`.

### 3. The dialog

- The dialog is wider (`max-w-4xl`) and its body scrolls.
- Header figures: the total, and `N.Nx the typical $Y.YY`. From 1.5x the ratio uses the attention colour.
- Under it, which jobs are compared: `Compared with 18 merged jobs of 500 to 2,000 changed lines`, or `Compared with all 120 merged jobs`, or `Not enough finished jobs to compare yet`.
- The comparison table has the rows of the sketch. A missing value shows `not recorded`. Without `typical` the last column is left out.
- The chart tabs stay as they are.
- Run table: number, role, round, model, time, turns, context at start and end, resumed, cost, and the stop reason when it is not `done`.
- `Sent back`: one line for each setback with its gate, round and detail. The section is left out when there is none.
- A running job is compared as it is, and the existing note says the running agent is not counted.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| A peer's log is missing or unreadable | That job is not a peer |
| Old log lines without `secs` or `turns` | The run shows `not recorded`, and the sum leaves the job's value `null` if no run has it |
| No `diff-cap` gate | `lines` is `null`, and all peers are used |
| Typical value is 0 | No ratio is shown |
| Files outside the jobs folder, through a link | Skipped, as `job_file` does today |
| A reply from an older server | The dialog shows what it shows today |

## Testing

- `dashboard/src/job_cost.rs`: run fields are read and absent ones are null, summary sums and rounds, lines from the last `diff-cap`, peers by size, fallback to all peers, fewer than 5 peers, setbacks order and caps, an unmerged or unpriced job is no peer.
- `dashboardv1/tests/job-cost.spec.tsx`: the comparison table, the ratio and its colour, each of the three comparison sentences, `not recorded`, the run table, setbacks, a reply without the new fields.
- An end-to-end test opens the dialog in light and dark with no policy violation.

## Files changed

`dashboard/src/job_cost.rs` and `server.rs`, `dashboard/src/home_mode.rs` if it needs the board, `dashboardv1/src/features/job-cost/`, `lib/job-cost.ts`, `api/schemas.ts`, `api/types.ts`, the tests, and the cost sentence in `docs/reference/software-factory.md`.

## Constraints

- No new dependency, read only, `default-src 'self'` stays.
- Figures remain estimates from list prices and say so.

## Acceptance criteria

- The dialog shows the total and its ratio to the typical cost.
- It names which jobs it compares with, and prefers jobs of a similar size.
- The comparison table has changed lines, runs, rounds, turns, time and the three role costs.
- Every run is listed with time, turns and context size.
- A job that was sent back lists why.
- A job with fewer than 5 peers still shows its own figures.

## Decisions

- What should the dialog add? Options: comparison with a typical job, this job in detail only, both with written findings. Chosen: comparison, with the job's detail below it. Decided by: call
- What is typical? Options: all merged jobs, jobs of a similar size. Chosen: similar size with a fallback to all. Decided by: call
