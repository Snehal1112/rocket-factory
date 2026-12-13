# Approve and rework under the job lease

## Goal

An approve and a rework of the same job can never mix: whichever takes the job lease first wins, and
the other is refused and changes nothing. Fixes #167, #169, #170 and #171.

## Overview

`factory approve` reads the job, decides, and only then takes the job lease. `factory rework` takes no
lease at all. So each can act on a job the other has just changed.

| What happens at the same moment | Result today |
|---|---|
| A rework lands after approve read the job | The head is the same, so the second check passes. The stage moves from `build` to `approve`, the job merges and the note is lost (#167) |
| An approve lands after rework read the job | The rework ends in an error, but it has already written its note and marked the waiver superseded, so the merged job files no waiver tickets |
| A cancel lands after approve read the job | The approve is refused, but `waivers.json` may already hold the waiver |

The window is normally milliseconds. The cost is a merge the owner had just sent back.

## Current state

| Piece | Where | Today |
|---|---|---|
| Approve | `crates/factory-cli/src/commands.rs:807` | Checks, takes the project and job lease, then checks only the head again (`take_leases_then_recheck`, `refuse_if_moved`) |
| Stage move | `commands.rs:909` | `resume_logged` from `needs-human`, else `set_stage_logged`, which allows `build` to `approve` as a forward move (`crates/factory-core/src/stage.rs:50`) |
| Rework | `commands.rs:978` | No lease. Writes the note files, the ledger and the waivers, then the board |
| Cancel | `commands.rs:1082` | One board update that refuses a live job lease unless `--force` is given |
| Job lease alone | `crates/factory-engine/src/compat.rs:554` `hold_job` | Takes the job lease without the project lease. `factory tickets` uses it |
| A head for a job without one | `crates/factory-core/src/board.rs` `moved_refusal` | No refusal, so the API queues the approve and the child refuses it later (#169) |

No test fails when the second check is removed from `approve` itself (#170).

## Non-goals

- Showing a refused queued approve in the dashboard (#168).
- Waiting for a lease. A busy job or project is refused at once, as today.
- Comparing the review a waiver was given for. An approve covers a commit, not a review.
- Any change to `cancel`, `retry`, `sync`, `run` or the lease rules. `cancel --force` still overrides
  a live lease.

## Approaches

| Considered | Trade-off | Chosen |
|---|---|---|
| A. Take the lease first, then read and decide once, in both commands | One rule in one place. In a busy project a bad approve says "busy" before the real reason | **Yes, owner** |
| B. Check before and after the lease | The real reason comes first, but the rule runs twice and the second run is hard to test | No |
| C. Fix approve only | Smallest, but a refused rework still damages the waiver | No |

## Design

```
approve: check the arguments -> job exists? -> project lease + job lease -> read -> decide -> write -> merge
rework:  check the note      -> job exists? -> job lease                 -> read -> decide -> write
```

### 1. Approve

- The argument checks stay first: the head format, the reason format and the project settings.
- A job id that is not on the board is refused before any lease, so a typo never reads as "busy".
- Then approve takes the project lease and the job lease, reads the job once, and runs every check on
  that copy, in today's order: cancelled, stage, batch, moved head, files outside the project folder,
  `approve_refusal`. The waiver, the gate line and the ledger line use the same copy.
- `take_leases_then_recheck` and `refuse_if_moved` are deleted with their tests.
- The leases are released on every refusal.

### 2. The stage move

The board update that moves the job to `approve` accepts only a job in `needs-human` or `approve` with
the head that was judged. Anything else is an error and nothing merges. This covers the one command
that may still change a leased job: `cancel --force`, with or without a rework after it.

### 3. Rework

- The note check stays first. A job id that is not on the board is refused before the lease.
- Then rework takes the job lease with `hold_job`, reads the job, and only then decides and writes.
- It does not take the project lease, so a parked job can be reworked while another job of the project
  runs.
- When another live driver holds the job lease, it is refused with the same text as `run`:
  `job is leased by <owner> for another <n> seconds`. No file, ledger line, waiver or board field changes.
- The lease is released when the command ends. A lease of a dead driver is taken over, as elsewhere.

### 4. A head for a job that has none

`moved_refusal` also refuses when a head was sent and the job has none:
`job 012 has no commit, but you approved aaaaaaa, look at it again`. The API then answers `409 conflict`
and queues nothing, and the CLI refuses with the same text. An approve without a head does not change.

### 5. Docs (#171)

- `factory-user-guide.md` 6.5: the `--head` row no longer says "before and after", and the refusal table
  gets the moved, no-commit, bad-head, busy and leased rows. 6.6 gets the leased refusal.
- `factory-admin-manual.md`: the `approve` row lists `--head <sha>`.
- `software-factory.md`: the approve row says that the job is judged under the leases, and that a job
  whose base moved merges a newer sync commit, which was checked and reviewed again. The rework row
  names the job lease.
- `factoryd-api.md`: the approve row names the no-commit conflict, and the rework row the `409` of a
  leased job.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| Approve while another job runs | `project is busy`, exit 75, even when the job could not be approved |
| Queued approve in a busy project | `factoryd` keeps it and runs it again. It is judged again then |
| Rework while this job is being approved | Refused as leased, the waiver stays valid |
| Approve after a rework won | `job 012 is in stage build, approve needs needs-human or approve`, no waiver is written |
| Rework while another job runs | Works as today |
| `cancel --force` during an approve, before the stage move | The stage move fails, nothing merges |
| Same case with `--waive` | The waiver may stay on the cancelled job. It files no ticket, because tickets need a merge, and a rework marks it superseded |
| Unknown job id | `no job with id 099`, also in a busy project |

## Testing

Commands: `cargo test -j4 -p factory-core`, `-p factory-supervisor` and `-p factory-cli`.

- **factory-core**: `a_head_for_a_job_without_one_is_refused`.
- **factory-supervisor**: `queue_approve_refuses_a_head_for_a_job_without_one`, and through the API
  `a_head_for_a_job_without_one_is_a_conflict`.
- **factory-cli**, unit: `only_the_judged_job_moves_to_approve` over the stages, a changed head and a
  cancelled job.
- **factory-cli**, through the real commands:
  - `approve_judges_the_job_only_under_the_lease`: with the project lease held, a job in stage `build`
    answers "busy", not its stage. This fails when the checks run before the lease.
  - `approve_is_refused_while_the_job_is_leased`, `rework_is_refused_while_the_job_is_leased`: the board,
    ledger, job files and waivers are the same before and after.
  - `a_refused_rework_keeps_the_waiver`.
  - `an_approve_after_a_rework_is_refused`: it writes no waiver, and the note is still there.
  - `rework_works_while_another_job_runs`, `rework_releases_the_job_lease`.
  - `an_unknown_job_is_named_in_a_busy_project`, for both commands.
  - The existing head tests in `new_to_merged.rs` now cover the only check there is.

## Files changed

`crates/factory-core/src/board.rs`, `crates/factory-supervisor/src/admit.rs` and `api/write.rs` (tests),
`crates/factory-cli/src/commands.rs`, `crates/factory-cli/tests/project_lease_cli.rs` and
`new_to_merged.rs`, and the four docs of design part 5.

## Constraints

- `commands.rs`, `board.rs` and `admit.rs` are safety files, so the job waits for the owner.
- No board, ledger or event format change, no new setting, no new dependency.
- It starts after job 132, because both edit `software-factory.md`.

## Acceptance criteria

- An approve reads and judges the job only while it holds the project lease and the job lease.
- A rework changes nothing when another live driver holds the job lease.
- After a rework, an approve of the old state is refused, merges nothing and writes no waiver.
- A refused rework leaves the waiver of the running approve valid.
- A rework still works while another job of the same project runs.
- The stage moves to `approve` only from `needs-human` or `approve`, and only with the judged head.
- A head sent for a job without one is a conflict in the API and queues nothing, and the CLI refuses it.
- Taking the checks out from under the lease makes a test fail.
- The four docs match the new behaviour.

## Decisions

- How do approve and rework use the lease? Options: A lease first and one check, B a check before and after, C approve only. Chosen: A. Decided by: user
- Does a rework take the project lease too? Options: the job lease only, both. Chosen: the job lease only, so a parked job can be reworked while another runs. Decided by: user
- What does an approve with a head do for a job that has none? Options: refuse at once, queue it as today. Chosen: refuse at once. Decided by: user
- Is #171 part of this job? Options: yes, separate. Chosen: yes, because the docs describe the same refusals. Decided by: user
