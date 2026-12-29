# Job changes panel

> **Spec:** docs/superpowers/specs/2026-12-29-job-changes-drawer-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** Each job card with committed work gets a Changes button that opens a read-only side panel with the changed files and their diffs, merged jobs included.

**Commit:** feat(dashboard): show the changes of a job

**Architecture:** `factory-git` returns the changed files and capped patches of two commits. The dashboard server picks the two commits from the job ledger or the board and serves them on a route beside the cost route. The React page draws them in a side panel on the native dialog.

**Tech Stack:** Rust (git2 through `factory-git`, `tiny_http`, `serde`), React 19, TypeScript, zod, Tailwind v4, Vitest, Playwright, Bun.

## Global Constraints

- Never shell out to git. The dashboard reads git only through `factory-git`.
- A merged job shows a commit only when its message has the line `Factory-Job: <id>` with this job's id.
- Root mode reads the base branch from `<root>/.claude/factory/config.toml` with `factory_core::Config::parse`, never a hardcoded `main`.
- The content security policy does not change. No `<style>` element, no `dangerouslySetInnerHTML`, no `vaul`, no new frontend package.
- A patch is cut at a line end above 200 KiB. Once patches add up to 2 MiB, later files have an empty patch and `cut` true. At most 500 files are listed and `omitted` counts the rest.
- `source` is `merged`, `branch` or `already-there`. `status` is `added`, `modified`, `deleted` or `renamed`.
- The reply never holds the repo's folder, a session id or the API token.
- Colours come only from `dashboardv1/src/styles/tokens.css`, which does not change.
- `dashboard/static/`, the board file, the ledger and the driver do not change.
- `cargo test -j4 -p <crate>` and `cargo test -j4 --manifest-path dashboard/Cargo.toml <filter>`. Never `--workspace`, `--all` or `CARGO_TARGET_DIR`.
- Run frontend scripts as `bun run --cwd dashboardv1 <script>`. Never npm or Yarn.
- No unwrap in production Rust. Comments are short full sentences that end with a period. No emojis.

## Review Focus

1. A merged job with no merge line, or one that records another job's commit. The user expects "No changes recorded", never "changed no files" or another job's diff. Pinned by `a_merged_job_without_a_merge_line_is_not_found` and `a_recorded_commit_of_another_job_is_not_shown`.
2. A job whose files were already on the base branch. The user expects that note, never another job's diff. Pinned by `an_already_there_job_has_no_files`.
3. A base branch merged into the job branch. The user expects only the job's own files. Pinned by `a_branch_diff_leaves_out_files_merged_from_the_base`.
4. A very large or binary file. The user expects a cut or "not shown" note, never a hung page. Pinned by `a_long_patch_is_cut_at_a_line_end` and `a_binary_file_has_no_patch`.
5. Code that looks like markup in a diff. The user expects it shown as text. Pinned by `markup_in_a_patch_is_shown_as_text`.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-git/src/changes.rs` (new), `lib.rs` | changed files and capped patches of two commits |
| `dashboard/src/changes.rs` (new) | picking the commits and the reply type |
| `dashboard/src/server.rs`, `home_mode.rs`, `model.rs`, `main.rs`, `Cargo.toml` | the route, `head` and `base` in the state reply, the dependency |
| `dashboardv1/src/ui/drawer.tsx` (new) | side panel on the native dialog |
| `dashboardv1/src/lib/patch.ts` (new) | patch text to numbered lines |
| `dashboardv1/src/features/changes/ChangesDrawer.tsx`, `FileList.tsx`, `DiffView.tsx` (new) | the panel |
| `dashboardv1/src/api/`, `features/cards/JobCard.tsx`, `features/board/`, `App.tsx` | query and button wiring |

---

### Task 1: Changed files in factory-git

**Files:**
- Create: `crates/factory-git/src/changes.rs`, `crates/factory-git/tests/changes.rs`
- Modify: `crates/factory-git/src/lib.rs`

**Interfaces:**
- Produces, exported from the crate root:

```rust
pub struct FileChange {
    pub path: String,
    pub old_path: Option<String>, // Only for a rename.
    pub status: FileStatus,       // Added, Modified, Deleted, Renamed.
    pub added: usize,
    pub removed: usize,
    pub binary: bool,
    pub patch: String,            // Hunks only, from the first `@@` line.
    pub cut: bool,
}
pub struct ChangeLimits { pub file_bytes: usize, pub total_bytes: usize, pub files: usize }
pub struct Changes { pub files: Vec<FileChange>, pub omitted: usize }
impl Repo { pub fn file_changes(&self, base: &str, head: &str, limits: &ChangeLimits) -> Result<Changes>; }
```

- [ ] **Step 1: Read** the spec section Design 2, `crates/factory-git/src/diff.rs`, `tree_diff` and `commit_of` in `repo.rs`, and `tests/common/mod.rs`.
- [ ] **Step 2: Write the failing tests** in `tests/changes.rs` with `common::Fixture` and `commit_files`. Use limits of 200 KiB, 2 MiB and 500 unless a test lowers them.

```rust
#[test]
fn added_and_modified_files_carry_counts_and_hunks() {
    let fx = common::Fixture::new();
    let base = fx.main_sha();
    let (_, head) = fx.job_branch("factory/x", &[("a.txt", "one\ntwo\n")]);
    let changes = fx.repo().file_changes(&base, &head, &LIMITS).expect("changes");
    assert_eq!(changes.omitted, 0);
    let file = &changes.files[0];
    assert_eq!((file.path.as_str(), file.status), ("a.txt", FileStatus::Added));
    assert_eq!((file.added, file.removed, file.binary, file.cut), (2, 0, false, false));
    assert!(file.patch.starts_with("@@ "), "{}", file.patch);
    assert!(file.patch.contains("+one\n+two\n"));
}
```

| Name | Input | Assertions |
|---|---|---|
| `deleted_and_renamed_files_are_named` | one file removed, one moved with the same content | statuses `Deleted` and `Renamed`, `old_path` is the old name only for the rename |
| `a_binary_file_has_no_patch` | content with a `\0` byte | `binary` true, `patch` empty |
| `a_long_patch_is_cut_at_a_line_end` | `file_bytes` 40, ten lines | `cut` true, `patch` at most 40 bytes and ends with `\n` |
| `files_over_the_total_have_no_patch` | `total_bytes` 40, three files | the first has a patch, the last has an empty patch and `cut` true |
| `files_over_the_count_are_omitted` | `files` 1, three files | one file, `omitted` 2 |
| `a_missing_commit_is_not_found` | head `0000000000000000000000000000000000000000` | `expect_err` matches `GitError::NotFound` or `GitError::Git` with the not found code |

- [ ] **Step 3: Run** `cargo test -j4 -p factory-git --test changes`. Expected: FAIL to compile, `no method named `file_changes``.
- [ ] **Step 4: Implement `file_changes`** in `changes.rs`: `tree_diff`, then `find_similar` with renames, then one `git2::Patch::from_diff` per delta for the hunks and line stats. Files keep the diff's order. A non UTF-8 byte is replaced. Make `tree_diff` reachable inside the crate as it already is.
- [ ] **Step 5: Run** `cargo test -j4 -p factory-git`, `cargo fmt -p factory-git` and `cargo clippy -j4 -p factory-git --all-targets -- -D warnings`. Expected: PASS, no warning.

### Task 2: The changes route

**Files:**
- Create: `dashboard/src/changes.rs`
- Modify: `crates/factory-git/src/changes.rs`, `crates/factory-git/tests/changes.rs`, `dashboard/Cargo.toml`, `dashboard/src/server.rs`, `home_mode.rs`, `model.rs`, `main.rs`, `dashboard/README.md`
- Test: the `tests` modules of `changes.rs`, `server.rs` and `home_mode.rs`

**Interfaces:**
- Consumes: `factory_git::{Repo, ChangeLimits, Changes, FileChange, FileStatus, GitError}` and `Repo::file_changes(base, head, limits)`, `Repo::merge_base(a, b)`, `factory_core::Config::parse`. `park::job_file(paths, board, id, "progress.md")`.
- Produces: `GET /api/jobs/<id>/changes` and `GET /api/projects/<project>/jobs/<id>/changes` returning `{"source", "commit", "files": [{"path","old_path","status","added","removed","binary","patch","cut"}], "omitted"}`. `commit` is the 7 character sha of the diffed head, or null for `already-there`. The state reply's jobs carry `head` and `base`, left out when the board has none.

- [ ] **Step 1: Read** the spec sections Design 1 and 2 and the edge case table, `park.rs` (`job_file`), `job_cost.rs` (`load_cost`), `api_cost` in `server.rs`, `project_cost` and the test `setup` in `home_mode.rs`.
- [ ] **Step 2: Add the dependencies** `factory-git = { path = "../crates/factory-git" }` and `factory-core = { path = "../crates/factory-core" }`. `git2` is a dev-dependency too (`version = "0.19", default-features = false`) to build test repositories.
- [ ] **Step 3: Write the failing tests** in `changes.rs` over a temporary git repository built with git2, plus a board and a job folder as the cost tests build them.

| Name | Job and ledger | Expected |
|---|---|---|
| `a_merged_job_shows_its_merge_commit` | stage `merged`, ledger `Task 1: complete (merge <sha>)` | `source` `merged`, `commit` the first 7 of `<sha>`, exactly the files of that commit |
| `a_recorded_commit_of_another_job_is_not_shown` | merge line points at a commit on `main` whose message has `Factory-Job: 999`, then one with no trailer | both 404 `No changes recorded for this job` |
| `the_last_merge_line_wins` | two merge lines with different shas | the second sha |
| `an_unmerged_job_shows_its_branch` | stage `needs-human`, board `head` | `source` `branch`, the branch files |
| `a_branch_diff_leaves_out_files_merged_from_the_base` | `main` advances and is merged into the branch | only the job's file |
| `a_merged_job_without_a_merge_line_is_not_found` | stage `merged`, `head` set, no merge line | 404 `No changes recorded for this job` |
| `an_already_there_job_has_no_files` | ledger has `the files of this job were already on main, no commit added` and a merge line | `source` `already-there`, `commit` null, `files` empty |
| `a_job_without_a_head_is_not_found` | stage `build`, no `head` | 404 `No changes recorded for this job` |
| `a_commit_that_is_gone_is_not_found` | merge line with forty zeros | 404 `The commit for this job is no longer in the repository` |
| `a_folder_that_is_no_repository_is_an_error` | repo path is an empty folder | 500 `cannot read the repository` |
| `a_bad_job_id_is_not_found` | id `zz` | 404 |
| `a_ledger_outside_the_jobs_folder_is_not_read` | `progress.md` is a symlink out of the jobs folder, stage `merged` | 404 |

  Every merge commit the other tests expect to see carries `Factory-Job: <id>` in its message.

  In `server.rs`, `root_mode_uses_the_configured_base_branch` (config `base_branch = "trunk"`, an unmerged job branched from `trunk`), `a_broken_project_config_is_an_error` (500 `cannot read the project config`), `the_changes_route_answers_in_root_mode` and `the_state_reply_carries_head_and_base`. In `home_mode.rs`, `the_changes_route_reads_the_project_repo`, which also asserts the body holds neither the token nor the repo's folder.

- [ ] **Step 4: Run** `cargo test -j4 --manifest-path dashboard/Cargo.toml changes`. Expected: FAIL to compile, the `changes` module does not exist.
- [ ] **Step 5: Implement** `pub fn load_changes(paths: &Paths, board: &Board, repo: &Path, base_branch: &str, id: &str) -> ChangesLoad` with the variants `Found(ChangesView)`, `NotRecorded`, `Gone`, `Unreadable`, `BadConfig`. The order is in spec Design 1: a `merged` job uses only its ledger (the already-there line first, then the last merge line, diffed from `<sha>^1`); any other job uses `merge_base(base_branch, head)..head`. A merge commit counts only when its message has the exact line `Factory-Job: <id>`; else the result is `NotRecorded`. `factory-git` has no message reader yet, so add `pub fn commit_message(&self, rev: &str) -> Result<String>` to `crates/factory-git/src/changes.rs` with a test `commit_message_returns_the_whole_message`. Read at most `LOG_WINDOW_BYTES` of the ledger's tail. The limits are 200 KiB, 2 MiB and 500.
- [ ] **Step 6: Wire the route** beside `cost` in both modes. Root mode: the repo is `--root` and the base branch comes from the project config (the default when the file is absent, `ChangesLoad::BadConfig` when it cannot be read or parsed, 500 `cannot read the project config`), so `Project` gets `pub root: Option<PathBuf>`, set in `App::for_root`. Home mode: the repo is the entry's `repo` and the base branch its `baseBranch`, `main` when absent. Add optional `head` and `base` to the dashboard `Job`, with the same lenient serde attributes as `budget_weighted`.
- [ ] **Step 7: Run** `cargo test -j4 --manifest-path dashboard/Cargo.toml`, `cargo fmt --manifest-path dashboard/Cargo.toml` and `cargo clippy -j4 --manifest-path dashboard/Cargo.toml --all-targets -- -D warnings`. Expected: PASS, no warning. `dashboard/Cargo.lock` changes.
- [ ] **Step 8: Add the two routes** to the table in `dashboard/README.md`.

### Task 3: The panel and the button

**Files:**
- Create: `dashboardv1/src/ui/drawer.tsx`, `src/lib/patch.ts`, `src/features/changes/ChangesDrawer.tsx`, `FileList.tsx`, `DiffView.tsx`, `tests/patch.spec.ts`, `tests/changes-drawer.spec.tsx`, `tests/e2e/changes.e2e.ts`
- Modify: `src/api/schemas.ts`, `types.ts`, `client.ts`, `hooks.ts`, `src/features/cards/JobCard.tsx`, `src/features/board/Board.tsx`, `Column.tsx`, `src/App.tsx`, the tests that render `Board` or `JobCard`, `docs/reference/software-factory.md`

**Interfaces:**
- Consumes: the reply `{source, commit, files[], omitted}` of `GET <projectBase>/jobs/<id>/changes`. Errors are plain text with status 404 or 500. `job.head` in the state reply.
- Produces: `changesSchema`, `type Changes`, `fetchChanges(mode, project, id)`, `useJobChanges(project, id)`, the `onChanges: (jobId: string) => void` prop on `Board`, `Column` and `JobCard`, and `parsePatch(patch: string): PatchLine[]` with `type PatchLine = { kind: "hunk" | "add" | "del" | "same"; old: number | null; new: number | null; text: string }`.

- [ ] **Step 1: Read** the spec sections Design 3 and 4 and the edge case table, `src/ui/dialog.tsx`, `features/job-cost/JobCostDialog.tsx`, the cost wiring in `JobCard.tsx` and `App.tsx`, `fetchJobCost` and `useJobCost`, and `tests/e2e/job-cost.e2e.ts`.
- [ ] **Step 2: Write the failing tests** in `tests/patch.spec.ts`:

```ts
it("numbers_both_sides_from_the_hunk_header", () => {
  const lines = parsePatch("@@ -4,2 +4,2 @@ fn a() {\n same\n-old\n+new\n");
  expect(lines.map((l) => [l.kind, l.old, l.new, l.text])).toEqual([
    ["hunk", null, null, "@@ -4,2 +4,2 @@ fn a() {"],
    ["same", 4, 4, "same"],
    ["del", 5, null, "old"],
    ["add", null, 5, "new"],
  ]);
});
```

  Also `an_empty_patch_has_no_lines` and `a_no_newline_marker_is_not_a_line`.

- [ ] **Step 3: Write the failing panel tests** in `tests/changes-drawer.spec.tsx`, stubbing `fetch` as the cost dialog tests do.

| Name | Reply | Assertions |
|---|---|---|
| `it_lists_the_files_and_selects_the_first` | two files, `source` `merged`, `commit` `fe221cb` | header shows `2 files`, the totals and `Merged fe221cb`; the first file's lines show |
| `a_click_and_the_arrows_move_the_selection` | two files | click shows the second diff, ArrowUp goes back |
| `an_unmerged_job_says_so` | `source` `branch` | `Not merged yet` |
| `an_already_there_job_explains_itself` | `source` `already-there` | `This job's files were already on the base branch` |
| `a_job_with_no_files_says_so` | `source` `merged`, no files | `This job changed no files` |
| `binary_and_cut_files_say_so` | one of each | `Binary file, not shown`, `This file is too large to show in full` |
| `markup_in_a_patch_is_shown_as_text` | patch `+<img src=x onerror=alert(1)>` | the text is on screen and `document.querySelector("img")` is null |
| `an_error_offers_try_again` | 404 text | the text and a `Try again` button |

  In the card tests, `a_job_with_a_head_has_a_changes_button` (name `Changes of job <id>`) and `a_job_without_a_head_has_none`.

- [ ] **Step 4: Run** `bun run --cwd dashboardv1 test`. Expected: FAIL, `@/lib/patch` and `@/features/changes/ChangesDrawer` cannot be resolved.
- [ ] **Step 5: Implement** the schema (lenient, as the cost schema), the client, the hook and `parsePatch`.
- [ ] **Step 6: Implement** `src/ui/drawer.tsx` with `Drawer` (`open`, `onOpenChange`, `title`, `children`), `DrawerHeader`, `DrawerTitle`, `DrawerDescription` on the native `<dialog>`, as `dialog.tsx` does. It sits at the right, full height, `w-[90vw]`, and slides in with `motion-safe:` classes only. Closing returns the focus to the button that opened it.
- [ ] **Step 7: Implement** the three feature components to spec Design 4: files grouped by folder in path order with status, counts and a bar in proportion to the largest file; rows as a `listbox` with up and down arrows; line numbers; `bg-success-wash` and `bg-destructive-wash` for added and removed lines, which keep `+` and `−`; `overflow-x-auto` on the diff; list above the diff under 640 px. Diff text is rendered as React children only.
- [ ] **Step 8: Wire the button** beside Cost, shown when `job.head` is set, and open the panel from `App.tsx` as the cost dialog is opened.
- [ ] **Step 9: Run** `bun run --cwd dashboardv1 test`, then `typecheck` and `lint` the same way. Expected: PASS.
- [ ] **Step 10: Write `tests/e2e/changes.e2e.ts`.** Start the React page as `job-cost.e2e.ts` does. Answer the changes request and add `head` to one job of the state reply with `page.route`. Open the panel and expect a file name, a diff line and no security policy violation, in light and dark.
- [ ] **Step 11: Run** `bun run --cwd dashboardv1 test:e2e`. Expected: PASS.
- [ ] **Step 12: Add one bullet** on the Changes button to the Dashboard section of `docs/reference/software-factory.md`.

Next plan: none
