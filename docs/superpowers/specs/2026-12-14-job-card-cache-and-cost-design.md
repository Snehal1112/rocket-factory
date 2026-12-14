# Job card: cache tokens and cost

## Intent

The dashboard job card shows only weighted tokens against the budget, for example `865K of 3M tokens (29%)`. A person cannot see how much of that came from cache, or what the job cost in money. Both are needed to judge whether a job was worth its spend.

## Goals

- The card shows the job's cache read, cache write and output tokens.
- The card shows the job's estimated cost in US dollars.
- A total that misses some runs is marked as partial, never shown as complete.

## Non-goals

- No dollar figures for jobs that finished before this change.
- No change to the budget, which stays in weighted tokens.
- No cost in `factory tokens`, `factory costs` or the cost panel.

## Constraints

- Board JSON must stay compatible with the dashboard, so new fields are optional.
- The board and `usage.jsonl` are written only by the driver.

## Approaches

1. **Record the cost Claude Code reports (picked).** Each run's `result` event carries `total_cost_usd`. It follows model prices with no table to maintain. It does not cover old jobs, and it is an estimate, not a bill.
2. **A price table in the factory.** It multiplies recorded tokens by a price per model and token type. It covers old jobs, but must be updated when models or prices change.

The user picked approach 1 on 2026-12-14.

## Design

The card gets a cost figure beside the token text and a second line under the bar:

```
1.02M of 3M tokens (34%)   ~$X.XX
[███████░░░░░░░░░░░░░]
cache read 5.68M (94%) · cache write 382K · output 75K
```

**Cache line**

- The figures come from the four counters the board already holds, so old jobs show this line too.
- The percentage is cache read divided by input plus cache write plus cache read.
- A job without the four counters shows no cache line.

**Cost**

- `factory-agent` reads `total_cost_usd` from the `result` event.
- The driver writes each run's own cost to its `usage.jsonl` line and adds it to the job on the board.
- A resumed session reports the earlier spend again, so each run's own cost is its reported total minus what that session had already reported. If the earlier figure is unknown, the run counts as unreported.
- A run is unreported when it has no cost figure, for example when it was killed before its `result` event.
- When any run of a job is unreported, the card shows `~$X.XX (partial)`.
- When no run of a job has a figure, as with all old jobs, the card shows no cost.
- The tooltip says the figure is Claude Code's estimate and not a bill.

**While an agent runs**

The weighted number can be ahead of the board. The cache line and the cost cover finished runs only, and the tooltip says so.

## Left to the builder

- The names of the new board and `usage.jsonl` fields.
- How the dashboard formats the numbers and styles the second line.
- Confirm with the installed Claude Code that a resumed run's total includes the earlier spend before subtracting it. If it does not, record the reported figure as it is.
- Check whether Codex reports a cost. If it does not, its runs are unreported.
- Update the card description in `docs/reference/software-factory.md`.
