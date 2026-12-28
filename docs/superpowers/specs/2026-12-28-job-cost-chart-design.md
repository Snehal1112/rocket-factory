# Job card: cost chart in a dialog

Status: approved by the owner on 2026-12-28. Nothing here is built.

## Goal

A Cost button on each started job card opens a dialog with a shadcn chart of the job's estimated dollars, split by run, by role and by token type.

## Intent

The owner wants to open any job and see what it really cost and where the money went. `factory tokens <id>` prints weighted tokens per role and per run, in a terminal and without money. Weighted tokens count output like input and Opus like Sonnet, so they do not show which part was expensive.

## Goals

- A **Cost** button on the job card opens a shadcn dialog with a shadcn chart. No table.
- The chart shows dollars, split by run, by role or by token type.
- It works for finished jobs too.
- A figure that is approximate or incomplete says so.

## Non-goals

- No change to the classic page (`--ui classic`). It stays the default.
- No change to `factory tokens`, `factory costs`, the budget, the board JSON or `usage.jsonl`.
- No comparison between jobs, no totals per project, no export.
- Agent runs outside the job's own log (spec reviews, intake) are not counted.

## Anti-goals

- A dollar figure that looks exact when a run has no known price.
- A looser content security policy to make the chart work.

## Approaches

**Where the chart opens**

1. **In a dialog (picked by the owner, 2026-12-28).** Room for jobs with many runs, and data loads only on click. One job at a time.
2. **Inside the card.** Two jobs can be compared, but the chart is small and pushes other cards down.

**Where the dollars come from**

1. **A price list in the dashboard server (approved with this design).** It prices past jobs and every slice of the chart. It must be updated when prices or models change.
2. **The cost Claude Code reports**, picked on 2026-12-14 for the older design. It covers only future jobs and gives one figure per run, so it cannot split dollars by token type.

This design replaces `2026-12-14-job-card-cache-and-cost-design.md`, whose plan was never built.

## What the owner sees

Real figures for job 144, at the prices below:

```
Job 144 · cost                                   $2.93 estimated
[ By run ]  [ By role ]  [ By token type ]

 1 R1 builder   ██████████████          $0.57
 2 R1 builder   ███████████████████     $0.78
 3 R1 builder   █████████               $0.35
 4 R1 reviewer  █████████████           $0.54
 5 R1 security  █████████               $0.36
 6 R2 builder   ████                    $0.18
 7 R2 reviewer  ██                      $0.07
 8 R2 security  ██                      $0.07
```

- **By run** opens first: one horizontal bar per run in log order, with its round and role, coloured by role.
- **By role**: one bar per role. For job 144: builder $1.89 (65%), reviewer $0.61 (21%), security review $0.43 (15%).
- **By token type**: cache write $1.21 (41%), output $0.86 (30%), cache read $0.85 (29%), input under $0.01.
- Each bar carries its dollar figure as text. Hover or keyboard focus adds the model and the four token counts.
- A line under the chart says it is an estimate from list prices, not a bill.
- The dialog scrolls when a job has many runs. Job 140 has 18.

**The button** shows on every job that has started. It shows no figure, because the board does not hold the cost.

**States**

| Case | What shows |
|---|---|
| Loading or failed request | A loading line, or the error text with "Try again" |
| No runs recorded | "No agent runs recorded for this job yet." |
| An agent is running | The finished runs, and a note that the running agent is not counted |
| A run with no known price | The run stays listed as "no price", and the total reads "at least $X" |
| Model logged only as `sonnet` (jobs 001 to 029) | Priced as Sonnet 5.5 and marked approximate |
| Runs with `usage_v` below 2 | Marked approximate, because their output was under-counted |
| Unreadable log lines | Skipped, and the note says how many |

## How it works

- **Server** (`dashboard/`): a new read-only route beside the park route, `GET /api/jobs/<id>/cost` in root mode and `GET /api/projects/<project>/jobs/<id>/cost` in home mode. It finds the job folder the way the park route does, with the same path checks, and reads that job's `usage.jsonl`. It returns the runs with tokens and dollars per token type, the totals, and the approximate, unpriced and skipped counts. It never returns paths, session ids or the API token.
- **Prices** live in one place in the server. Money is held as whole micro-dollars. Cache writes use the 1 hour price for `cache_creation_1h` tokens and the 5 minute price for the rest.
- **Page** (`dashboardv1/`): a cost dialog built like the park dialog, plus shadcn's `chart` component on Recharts. The page groups the runs for the three views.
- **Chart colours**: shadcn's chart writes its colours into an inline `<style>` element, which the policy `default-src 'self'` blocks. The copied component drops that element and sets the colours through the React `style` prop. Colours come from the existing theme tokens only.
- **Dependency**: `recharts` pinned to 3.11.3 (released 2026-11-29, supports React 19), installed with Bun.

**Prices per million tokens**, from the Anthropic pricing page on 2026-12-28:

| Model | Input | Cache write 5 min | Cache write 1 h | Cache read | Output |
|---|---|---|---|---|---|
| `claude-sonnet-5-5`, `claude-sonnet-5-6` | $2 | $2.50 | $4 | $0.10 | $10 |
| `claude-opus-5-5`, `claude-opus-5-6` | $4 | $5 | $8 | $0.20 | $20 |

Every job logged so far uses `claude-sonnet-5-5`, `claude-opus-5-5` or `sonnet`. Other models, Codex included, count as "no price" until added.

## Acceptance criteria

- Every started job card in the React page has a Cost button, and a job that has not started has none.
- The button opens a dialog on the By run view, with By role and By token type as tabs. No view is a table.
- The dialog for the eight logged runs of job 144 shows $2.93 estimated.
- Each row of the states table in "What the owner sees" behaves as written there.
- The chart draws in colour in light and dark with the unchanged content security policy and no violation.
- The cost routes work in root and home mode, are read-only, and never return a path or the API token.
- The classic page, the board JSON, `usage.jsonl` and `factory tokens` are unchanged.

## Checks

- Server tests: the job 144 total, the 1 hour split, each case in the states table, bad job ids, and both modes.
- Page tests: the button, the three views and each state.
- A browser test with the real policy header: the chart draws in colour, in light and dark, with no policy violation.
- Rebuild `dashboardv1/dist` before the dashboard, and update `docs/reference/software-factory.md` and `dashboard/README.md`.

## Left to the builder

- Names of the route's fields and of the new files.
- Which theme token each role and token type gets, readable in light and dark. The `frontend-design` skill guides the dialog's look within the existing theme.
- Bar height, spacing and tooltip layout.
