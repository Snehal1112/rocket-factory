# See a job's changes in a side panel

## Goal

Every job card with committed work gets a Changes button that opens a read-only side panel with all changed files and their diffs, for jobs waiting on the owner and for merged jobs.

## Overview

The owner wants to check what a job did from the dashboard, including after it merged. Today that needs `git show` in a terminal.

## Current state

| Part | Today | Where |
|---|---|---|
| Job routes | `park` and `cost`, GET only, in root and home mode | `dashboard/src/server.rs:345`, `dashboard/src/home_mode.rs` |
| Safe job files | `job_file` finds a file in a job folder and refuses anything outside it | `dashboard/src/park.rs` |
| Merge record | The job ledger `progress.md` has `Task N: complete (merge <40 hex sha>)` | job folder |
| Branch record | The board holds `base` and `head` of a job | `crates/factory-core/src/board.rs:72` |
| Git | `factory-git` wraps git2. Git is never shelled out. The dashboard does not use git yet | `crates/factory-git`, `dashboard/Cargo.toml` |
| Dialog | Built on the native `<dialog>`, because injected styles break the security policy | `dashboardv1/src/ui/dialog.tsx` |

Checked on 2026-12-29: all 137 merged jobs of this project have a recorded merge commit that is in the repo. In `rocket` 28 of 43 do. The diff files saved for the reviewer differ from what landed for 7 of 137 jobs.

## Non-goals

- No approve, rework, cancel or comment inside the panel.
- No syntax highlighting, no side-by-side view, no whole-file view beyond the diff context.
- No change to the classic page, the board file, the ledger or the driver.

## Anti-goals

- A panel that shows something other than what landed.
- A looser content security policy.

## Approaches

1. **Read the changes from git (picked by the owner, 2026-12-29).** Exactly what landed. The dashboard reads git for the first time.
2. **Serve the diff file saved for the review.** Smaller, but it differs from what landed for about 1 job in 20 and nothing shows which.

The shadcn Drawer uses `vaul`, which adds a `<style>` element at run time and builds on Radix Dialog. The policy `default-src 'self'` blocks that. So the panel takes shadcn's drawer shape and part names on the native dialog.

## Design

```
Changes button -> GET .../jobs/<id>/changes
                    ledger has a merge sha? -> diff  <sha>^1 .. <sha>                  source "merged"
                    else not merged, with a head? -> diff  merge-base(base branch, head) .. head  source "branch"
                    else                    -> 404
                 -> side panel: file list | selected file's diff
```

### 1. Which commits

- Merged: the last `complete (merge <sha>)` line of the ledger. The diff is from the first parent to that commit, and only when that commit is the job's own: its message has the trailer line `Factory-Job: <id>` with this job's id (`crates/factory-engine/src/message.rs:54`). The engine also records a sha that is only the tip of the base branch, for example when the job was merged by hand (`crates/factory-engine/src/merge.rs:481`, `:564`). Without the trailer the reply is 404 "No changes recorded for this job".
- Not merged: from the merge base of the project's base branch and the job's `head` to `head`, so changes merged in from the base branch are not shown. The base branch is `baseBranch` from the factory API in home mode. In root mode it is `base_branch` of `<root>/.claude/factory/config.toml`, read with `factory_core::Config::parse`, and `Config::default().base_branch` when the file or the setting is absent. A file that cannot be read or parsed gives 500 "cannot read the project config".
- A merged job with no merge line has no changes to show. Its head is already part of the base branch, so a branch diff would come out empty and read as "changed nothing".
- A merged job whose ledger says `the files of this job were already on <base>, no commit added` added no commit. Its recorded sha is the tip of the base branch, which is other work. The reply has `source` `already-there`, no commit and no files, and the panel says "This job's files were already on the base branch".
- The state reply does not send `head` today (`dashboard/src/model.rs`). Add it as an optional field that is left out when the board has none.
- The repository is `repo` from the factory API in home mode and `--root` in root mode. It is opened per request and only read.

### 2. The route

`GET /api/jobs/<id>/changes` and `GET /api/projects/<project>/jobs/<id>/changes`, beside `cost`.

```json
{
  "source": "merged",
  "commit": "fe221cb",
  "files": [
    { "path": "dashboard/src/job_cost.rs", "old_path": null, "status": "added",
      "added": 410, "removed": 0, "binary": false, "patch": "@@ -0,0 +1 @@\n+...", "cut": false }
  ],
  "omitted": 0
}
```

- `status` is `added`, `modified`, `deleted` or `renamed`. `old_path` is set only for `renamed`.
- A patch longer than 200 KiB is cut at a line end and `cut` is true.
- Once the patches add up to 2 MiB, later files come with an empty patch and `cut` true. At most 500 files are listed; `omitted` counts the rest.
- A binary file has `binary` true and an empty patch. Bytes that are not UTF-8 are replaced.
- The reply holds repo-relative paths and file content. It never holds the repo's folder, a session id or the API token.
- The reading code is a new function in `factory-git` that returns this list for two commits. The dashboard depends on `factory-git` and `factory-core` by path.

### 3. The button

- On each job card whose job has a `head`, beside Cost. Its accessible name is `Changes of job <id>`.
- A job that has not committed anything has no button.

### 4. The panel

```
 ┌ Job 148 changes        29 files  +1,834 −21      Merged fe221cb  ✕ ┐
 │ dashboard/src/                  │ job_cost.rs                      │
 │  job_cost.rs     +410 ▮▮▮▮▮     │  1     + //! The estimated cost  │
 │  server.rs        +38 ▮         │  2     + use std::io::Read;      │
 │ dashboardv1/src/features/       │ @@ -40,6 +41,9 @@                │
 │  JobCard.tsx      +14 ▮         │ 40 41    fn route() {            │
 └─────────────────────────────────┴──────────────────────────────────┘
```

- It slides in from the right and takes up to 90% of the width. Escape, the close button and a click outside close it, and the focus goes back to the button.
- The header shows the file count, the added and removed totals, and `Merged <sha>` or `Not merged yet`.
- The left column lists files grouped by folder, in path order, each with its status, line counts and a small bar in proportion to the largest file. The bar is the one visual accent: it shows where the work went.
- The first file is selected when the panel opens. Up and down arrows move the selection.
- The right side shows the selected file's diff with old and new line numbers. Added and removed lines have a tinted background and keep their `+` and `−` marks, so colour is not the only signal. Long lines scroll sideways.
- Under 640 px wide the file list sits above the diff.
- Colours and fonts come from the current tokens. A small slide runs on open and is off with reduced motion.
- `src/ui/drawer.tsx` holds `Drawer`, `DrawerHeader`, `DrawerTitle` and `DrawerDescription` on the native dialog. `vaul` is not added.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| Loading | A loading line |
| Request fails | The error text with "Try again" |
| Unknown job, or no merge commit and no head | 404, "No changes recorded for this job" |
| Merge commit or head no longer in the repo | 404, "The commit for this job is no longer in the repository" |
| Repository cannot be opened | 500, "cannot read the repository" |
| Job merged with no file change | "This job changed no files" |
| Binary file | "Binary file, not shown" |
| Cut patch | "This file is too large to show in full" under the diff |
| Merged job with no recorded merge commit, or a recorded commit without this job's trailer | 404, "No changes recorded for this job" |
| Project config that cannot be read in root mode | 500, "cannot read the project config" |
| Merged job whose files were already on the base branch | "This job's files were already on the base branch" |
| Cancelled job with a head | Shows its branch changes |

## Testing

- `crates/factory-git`: added, modified, deleted, renamed and binary files; the per-file cap; the total cap; a missing commit.
- `dashboard`: merged, branch and already-there sources, a merged job with no merge line, a merge line that points at another commit of the base branch, a root-mode base branch other than `main`, `head` in the state reply, the last merge line wins, bad job ids, a symlinked ledger outside the jobs folder, both modes, and a reply that holds no absolute path.
- `dashboardv1`: the button on and off, the file list, selection by click and arrows, each state above.
- A browser test with the real policy header: the panel opens with no violation in light and dark.

```bash
cargo test -j4 -p factory-git
cargo test -j4 --manifest-path dashboard/Cargo.toml
bun run --cwd dashboardv1 test
bun run --cwd dashboardv1 test:e2e
```

## Files changed

| Area | Change |
|---|---|
| `crates/factory-git/src/` | the file list and patches of two commits |
| `dashboard/Cargo.toml`, `dashboard/src/` | the `factory-git` and `factory-core` dependencies, a changes module, the route in both modes |
| `dashboardv1/src/` | the drawer part, the panel, the query, the card button |
| `dashboard/tests/seed-demo.sh`, `dashboardv1/tests/` | demo data and tests |
| `docs/reference/software-factory.md`, `dashboard/README.md` | the button and the route |

## Constraints

- No shelling out to git. No unwrap in production code.
- The security policy does not change. No new frontend package.

## Acceptance criteria

- A merged job's panel lists exactly the files of its merge commit, and never the files of a commit without this job's trailer.
- A job waiting for approval shows its branch changes against the base branch.
- A job with no committed work has no button.
- Each row of the edge case table behaves as written.
- The panel is read only and draws no security policy violation.

## Out of scope

- The cost dashboard, which has its own spec.

## Decisions

- What can the owner do in the panel? Options: read only, read and decide, comment on lines. Chosen: read only. Decided by: user
- Are merged jobs included? Options: only jobs waiting on the owner, merged too. Chosen: merged too. Decided by: user
- Where do the changes come from? Options: git, the saved review diff. Chosen: git. Decided by: user
- Which component draws the panel? Options: shadcn Drawer as it is, the same shape on the native dialog. Chosen: the native dialog, because the policy blocks `vaul`. Decided by: call
- One request or one per file? Options: one reply with capped patches, a list and then a request per file. Chosen: one reply, because the largest job diff seen is 248 KB. Decided by: call
- How is a job's own merge commit known? Options: its `Factory-Job` trailer, a tree comparison, trust the recorded sha. Chosen: the trailer, and no changes without it. Decided by: user
- Which base branch does root mode use? Options: always `main`, the project config. Chosen: the project config. Decided by: user
