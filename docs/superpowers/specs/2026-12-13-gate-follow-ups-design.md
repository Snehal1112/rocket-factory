# Gate follow-ups

## Goal

A card line says what its gate really checked, an approve merges only the commit the owner saw, and
Rocket and rocketvault get the same gates as rocket-factory. Fixes #157 to #163.

## Why

The gate audit of 2026-12-13 found 8 sound gates, 9 weak ones and 1 broken one. The safe auto-merge
series fixed the four problems that let unsafe code reach `main`. These are the rest.

## Non-goals

- New gates, and any new reason to park a job in rocket-factory.
- A browser test setup for the dashboard.
- Finding test markers inside code comments. A marker in a comment still counts.
- The gate record leftovers in #142 and #144.

It is a failure if a job that merges today starts to park because of the code changes here. The
project settings in part 4 do stop more jobs, on purpose.

## Approaches

| Part | Considered | Trade-off | Chosen |
|---|---|---|---|
| Delivery | Three factory jobs in a row, settings by hand | Small diffs, the risky ones wait for the owner | **Yes** |
| | One job | One large diff, all of it risky | No |
| Settings (#160) | A. Safe ones only | Fast checks, gaps stay | No |
| | B. A, plus formatting in rocketvault | One extra commit there | No |
| | C. Everything | Slower Rocket jobs that may stall | **Yes, owner** |
| Commit check (#161) | The page sends the commit it shows | Covers the whole time from page to merge | **Yes** |
| | Only store the commit when queued | Misses a job that moved while the page was open | No |
| Dialog test (#162) | Move the dialog's content into plain functions | Uses the existing `node --test` setup | **Yes** |
| | Add a DOM library | A new dependency for one dialog | No |

## Design

### 1. Gates tell the truth (job 1: #157, #158, #159)

**`no-tests`.** A diff has a test when one of these holds:

- A file under a test path has at least one added line. A deleted or only shortened test file no
  longer counts.
- An added line in a code file holds a marker as a whole word: the character before it is not a
  letter, a digit, `_` or `.`. A marker that starts with a symbol, such as `#[test]`, needs no such
  check. So `commit(`, `wait(` and `latest(` do not count.

Docs never count. The rule is the same for `test_markers` from the settings. Details: `test added in
<path>` (the first one, plus `+N more`) or `no code changed`. The fail and note texts stay.

Measured on 148 merged jobs with code: one changes, Rocket's 007, from `pass` to `note`.

**`format` and `lint`.** A code path is uncovered for a gate when no command of that gate was planned
for it. Doc files and `unchecked_paths` never count.

| Commands of this gate | Uncovered paths | Result |
|---|---|---|
| None | any | `skipped`, as today |
| All passed | none | `pass`, as today |
| All passed | some | `note`, `<commands>; not covered: a, b (+N more)` |
| One failed | any | `fail`, as today |

The `note` is only in the gate record. The `format` and `lint` entries in the job's reviews do not
change, so nothing new parks.

**Details.**

| Gate | Today | New |
|---|---|---|
| `spec-review` | a 64-character hash | `approved, review 1a2b3c4d` (the first 8 characters name the file) |
| `builder-guard` | empty | `3 guarded files unchanged`, counting only the files that exist |
| `builder` | `task 3 of 3` in fix rounds too | `fix round 2` in a fix round |
| `diff-cap` | `3400 / 4000 lines`, always `pass` | `note` from 80% of the cap, with `, close to the cap` |
| `machine` | `free 9000 MiB` | `free 9000 MiB, limit 2048 MiB` |
| `spec-check` | `2 plan warnings, 0 decision warnings` | the same, then `; first: <warning>` |
| `final-gate` | `reused the checks run` | `reused the checks run on <short head>` |

The record format does not change. Old lines keep their old text.

### 2. Approve covers one commit (job 2: #161)

- `factory approve` gets `--head <sha>`. When the job's head differs, it refuses: `job 012 moved from
  <short> to <short> since you approved it, look at it again`. It compares again after it takes the
  project lease, because the job can move before that.
- The approve API takes an optional `head`. When it differs from the board, the API answers with a
  conflict and queues nothing.
- The queued request stores the head: the one that was sent, else the board's head at that moment.
  `factoryd` passes it on as `--head`.
- The value must be 40 hexadecimal characters in all three places, because request files are not
  trusted.
- Requests without a head still parse and run as today. So does `factory approve <id>` by hand, and a
  job with no head.

This holds for every queued approve, not only one with an override reason.

### 3. The dialog (job 3: #162, #163)

- `projects.js` gets two plain functions with no DOM access. One returns what the dialog shows for an
  action and a job: title, field label, button text, warning, and whether Force shows. The other
  returns the request body. `app.js` only copies the values into the page.
- Every approve from the page sends the `head` of the job as shown when the click or the dialog
  opened, not when it was confirmed.
- Force shows on cancel only: `.act-dialog label[hidden] { display: none; }`.
- The warning ends the stop reason with a period when it has no end mark.

`node --test` covers the two functions for all five actions: approve, waive, override, rework and
cancel. The Force checkbox itself is checked once in a real browser, because the fault was in the CSS.

### 4. Settings (#160, by hand, after the three jobs)

These are the owner's local `project.toml` files. Each file is copied first, and the owner sees the
change before it is saved.

**Both:** `gate_record = true`, and `security_rules` written from the rules each project already has.

**Rocket:**

- Add `.github/**` and `**/*credential*` to `risk_paths`.
- List `bun run check` as `lint` instead of a plain command.
- Lint the six crates that have none: `rocket-app`, `rocket-export`, `rocket-import`,
  `rocket-infra`, `rocket-network`, `rocket-openapi`. A crate joins when its clippy is clean. For the
  others, one Rocket issue lists the backlog, and each joins once it is cleared.
- Add `cargo test -j4 -p {dependents}`, with the default cap of 6. A change to almost any library
  crate then also tests `rocket`, the Tauri app crate.

**rocketvault:**

- Add the `security` reviewer. It costs one more review per round.
- Format the 12 unformatted Go files in their own commit first. Then add
  `format = ["gofmt -d ."]` with `format_fails_on_output = true`, as in the go preset.
- Move `go vet ./...` and the two `bun run ... lint` commands to `lint`.

**Trial before the heavy ones.** A check command is stopped after 15 minutes, and this computer has
27 GB of memory. On 2026-12-13 the system ran out of memory twice and killed every terminal, all
Claude sessions and `factoryd`. So clippy on the six crates, `go vet` and `cargo test -j4 -p rocket`
each run once first: one at a time, with a memory limit, and with no factory job running. If the
`rocket` test passes the time or memory limit, the dependents rule stays off and the owner gets the
numbers and decides.

## Delivery

| Order | What | Merges by itself |
|---|---|---|
| 1 | Job 1, gates | No, safety files |
| 2 | Job 2, approve | No, safety files |
| 3 | Job 3, dialog | Yes, if checks and reviews pass |
| 4 | Build and restart `factoryd` and the dashboard together | By hand |
| 5 | Settings, with the trial | By hand |

Step 4 does both together, because an old `factoryd` refuses the new `head` field.

Each job also updates `docs/reference/software-factory.md`, and job 2 updates
`docs/reference/factoryd-api.md`.

## Left to the builder

Function names, where the coverage data of a check plan lives, and how long lists are cut. Use the
existing `capped_list` where it fits.

## Acceptance criteria

- An added line with `commit(` and no real test gives a `no-tests` note, and the pass detail names the test file.
- Two changed crates with a lint rule for one of them give a `lint` note that names the other crate's path, and the job does not park.
- Each of the seven detail lines in part 1 reads as in its table.
- `factory approve <id> --head <sha>` refuses when the job's head is another commit, before and after it takes the project lease.
- An approve through the API with an outdated `head` gets a conflict and queues nothing.
- A request file without `head`, and a plain `factory approve <id>`, work as today.
- The dialog's text, fields and request body are covered by `node --test` for all five actions.
- The Force checkbox shows in the cancel dialog only.

## Decisions

- Which settings of #160 change? Options: A the safe ones, B also formatting in rocketvault, C everything. Chosen: C everything. Decided by: user
- Is the written design right, with the Rocket dependents test behind a trial run, lint per clean crate, and a diff size note from 80% of the cap? Options: approve, change. Chosen: approve. Decided by: user
- How is the dialog tested? Options: plain functions, a DOM library. Chosen: plain functions. Decided by: call
- Which commit does an approve cover? The dashboard sends the commit it showed. What when a queued approve names none? Options: use the job's commit at queue time, refuse it, run as today. Chosen: the job's commit at queue time. Decided by: user
