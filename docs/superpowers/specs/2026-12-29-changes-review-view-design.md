# Changes panel: one review page and the commit message

**Commit:** feat(dashboard): make job changes easier to review

## Goal

Let a user review all changes of a job in one scrolling page that is easy to read, with the job's commit message on top.

## Overview

The Changes panel shows one file at a time, never wraps a long line, prints raw `@@` headers, tints a changed line as a whole, and never shows why the change was made. Reviewing a job of 37 files takes 37 clicks.

## Current state

| Piece | Today |
|---|---|
| `dashboardv1/src/features/changes/ChangesDrawer.tsx` | File list and the diff of the selected file only |
| `dashboardv1/src/features/changes/DiffView.tsx` | A `w-max` table with two number columns and a mark column |
| `dashboardv1/src/features/changes/FileList.tsx` | Listbox by folder, status letter, counts and a size bar |
| `dashboardv1/src/lib/patch.ts` | `parsePatch` returns `hunk`, `add`, `del` and `same` lines |
| `dashboard/src/changes.rs` | Reads the merge commit message only to check the `Factory-Job` line |

A waiting job's branch commits are `wip:` snapshots (`crates/factory-engine/src/build.rs:23`). The driver writes the real message at merge time from `commit-notes/` in the job folder (`crates/factory-engine/src/jobmsg.rs`).

## Non-goals

- Syntax colouring and a side-by-side view.
- Showing the unchanged lines between hunks. The reply has no file contents.
- Marking files as viewed, comments, or approving from the panel.
- A preview of the exact merge message of a waiting job.

## Design

```
header: Job 151 changes, 37 files, +2,799 −12, Merged 1320668, close
body:   file list | commit message
                  | file 1 header (pinned) and diff
                  | file 2 header (pinned) and diff
```

### 1. Commit message in the reply

`ChangesView` gets `messages: [{ "subject": string, "body": string }]`.

- `merged`: one entry, the merge commit message split at its first line. The body drops leading blank lines.
- `branch`: one entry per note in `<job folder>/commit-notes/`, ordered `build.md`, `task-N.md` by number, `round-N.md` by number. Parse with `factory_core::CommitNote::from_file_text`.
- `already-there`: empty.
- A note is read only when it resolves to a regular file inside the jobs folder. A missing folder, an unreadable or unparsable file, or a file over 16 KiB is skipped. At most 20 notes are read.
- A merge body over 16 KiB is cut at a character boundary and ends with a line `(cut)`.

### 2. Message block

The first block of the review column. It scrolls with the page.

- `merged`: the subject in semibold, then the body with its line breaks kept and lines wrapped. A body over 8 lines shows 8 lines and a `Show more` button, which becomes `Show less`.
- `branch`: the line `Not merged yet. These are the builders' notes. The commit message is written at merge.`, then each entry the same way.
- No entries: nothing is drawn.
- All text is a React child, never markup.

### 3. All files stacked

- Every file is a section in the order of the list, with a header pinned to the top of the column while its section is in view.
- The header has a fold button, the path (`old → new` for a rename), the counts and a `Copy path` button.
- A file starts folded when it is deleted or when `added + removed` is over 400. The header then says how many lines it holds.
- Sections use `content-visibility: auto`, so files out of view cost little.
- Clicking a file in the list, or moving with the arrow keys, unfolds it and scrolls it to the top.
- Scrolling marks the file at the top of the column as selected in the list. Without `IntersectionObserver` the mark only follows clicks and keys.
- Under the `sm` width the list sits above the column, as today.

### 4. Diff lines

- The table takes the column's width. Long lines wrap, and a wrapped line stays right of the number columns.
- The `@@` header is replaced by a quiet divider: `N unchanged lines`, followed by the text after the second `@@` when there is one. A hunk that starts at line 1 has no divider. N counts the lines of the new file between the hunks.
- A new pure function `hunkGaps` or an added field on the hunk line carries N.
- Changed words: within a hunk, a run of `del` lines followed by a run of `add` lines of the same length is paired line by line. Each pair is split into words, spaces and punctuation. The part between the common start and the common end gets a stronger tint. A pair with nothing in common, or with a line over 500 characters, gets no word tint. Runs of different length get none.
- The stronger tints are new tokens from `--success` and `--destructive`, set in `index.css` with `color-mix`.

### 5. File list

The size bar goes. The status letter, name and counts stay, so the names get the room.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| Binary file | Header and the note `Binary file, not shown` |
| Cut patch | The lines there are, then `This file is too large to show in full` |
| Renamed file with no changes | Header and the note `Renamed, no line changes` |
| Mode change only | Header and the note `No line changes` |
| No files | The existing empty texts, with the message block above them |
| Reply without `messages` | No message block |
| Clipboard refused | The button stays `Copy path` |

## Testing

- `dashboard/src/changes.rs`: `a_merged_job_carries_its_commit_message`, `a_waiting_job_carries_its_notes_in_order`, `a_note_outside_the_jobs_folder_is_skipped`, `a_large_note_is_skipped`, `an_already_there_job_has_no_message`.
- `dashboardv1/tests/patch.spec.ts`: `a_hunk_knows_its_unchanged_lines`, `the_changed_words_of_a_pair_are_marked`, `uneven_runs_have_no_word_marks`.
- `dashboardv1/tests/changes-drawer.spec.tsx`: `every_file_is_shown`, `large_and_deleted_files_start_folded`, `choosing_a_folded_file_unfolds_it`, `the_commit_message_is_on_top`, `a_waiting_job_says_the_notes_are_not_the_final_message`, `markup_in_a_message_is_shown_as_text`.
- `dashboardv1/tests/e2e/changes.e2e.ts`: updated for stacked files, light and dark, no policy violation.
- Commands: `cargo test -j4 --manifest-path dashboard/Cargo.toml`, `bun run --cwd dashboardv1 test`, `typecheck`, `lint`.

## Files changed

`dashboard/src/changes.rs`, `dashboardv1/src/features/changes/` (the drawer, `DiffView`, `FileList`, a new message block), `dashboardv1/src/lib/patch.ts`, `dashboardv1/src/api/schemas.ts` and `types.ts`, `dashboardv1/src/styles/index.css`, the tests above, and the one line about the panel in `docs/reference/software-factory.md`.

## Constraints

- No new dependency. The content security policy stays `default-src 'self'`, so no library that injects a style tag.
- Read only. The token and repository paths stay out of the reply.

## Acceptance criteria

- All listed files are on one scrolling page, each with a pinned header that folds it.
- Deleted files and files with more than 400 changed lines start folded.
- No diff line needs sideways scrolling.
- No raw `@@` header is shown, and the divider gives the count of unchanged lines.
- In a paired changed line, the changed words are tinted more strongly than the line.
- A merged job shows its commit subject and body above the files.
- A waiting job shows the builders' notes with the text that they are not the final message.
- The list marks the file in view and jumps to a clicked file.
- The panel works in light and dark with no policy violation.

## Out of scope

Everything under Non-goals.

## Decisions

- Which view? Options: one scrolling review page, that plus colouring and side-by-side, tidy only. Chosen: one scrolling review page. Decided by: user
- What does a waiting job show as its message? Options: `wip:` commits, the builders' notes, a rebuilt preview. Chosen: the builders' notes, because `wip:` subjects say nothing and a preview would copy driver logic. Decided by: call
- Fold limit of 400 changed lines, and lines always wrap. Decided by: call
