# Changes Review Page Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
> **Spec:** docs/superpowers/specs/2026-12-29-changes-review-view-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** Let a user review all changes of a job on one easy page, with the commit message on top.

**Commit:** feat(dashboard): make job changes easier to review

**Architecture:** The changes reply gets `messages`. Two pure functions in `lib/patch.ts` give the unchanged-line counts and the changed words. The panel stacks every file under the message.

**Tech Stack:** Rust (dashboard), React 19, Tailwind v4, Vitest, Playwright. No new dependency.

## Global Constraints

- No new dependency, and the content security policy stays `default-src 'self'`.
- Read only. No token and no repository path in the reply.
- All message and patch text is a React child, never markup.
- Run `bun` with `--cwd dashboardv1` and never an absolute `--cwd` path. Fix formatting with `bun run --cwd dashboardv1 lint --write`.

## Review Focus

1. A patch with `-` and `+` runs split by a `same` line: each run pairs only with its neighbour. `runs_apart_are_not_paired` (Task 2).
2. A pair of lines that differ only in indentation: only the indentation is tinted. `an_indent_change_marks_only_the_indent` (Task 2).
3. A note file that is a link to a file outside the jobs folder: it is skipped. `a_note_outside_the_jobs_folder_is_skipped` (Task 1).
4. A reply without `messages` from an older server: the files still show and no message block is drawn. `a_reply_without_messages_still_shows_the_files` (Task 3).
5. Two jobs opened one after the other: fold state does not carry over. `fold_state_starts_fresh_for_each_job` (Task 3).

## File Structure

| File | Responsibility |
|---|---|
| `dashboard/src/changes.rs` | Adds `messages` to the reply |
| `dashboardv1/src/lib/patch.ts` | Unchanged-line counts and changed words |
| `dashboardv1/src/features/changes/CommitMessage.tsx` (new) | The message block |
| `dashboardv1/src/features/changes/DiffView.tsx` | One foldable file section |
| `dashboardv1/src/features/changes/ChangesDrawer.tsx` | Stacks the sections and links them with the list |
| `dashboardv1/src/features/changes/FileList.tsx` | Drops the size bar |

---

### Task 1: The commit message in the reply

**Files:**
- Modify: `dashboard/src/changes.rs`

**Interfaces:**
- Produces: `ChangesView.messages: Vec<MessageView>`, `pub struct MessageView { pub subject: String, pub body: String }` (both `Serialize`). JSON key `messages`, always present.

- [ ] **Step 1: Read** `dashboard/src/changes.rs` with its test fixture `Fx`, `job_file` in `dashboard/src/park.rs`, and `CommitNote::from_file_text` in `crates/factory-core/src/commitmsg.rs`.

- [ ] **Step 2: Write the failing tests** in the `tests` module:

```rust
fn note(fx: &Fx, name: &str, text: &str) {
    let dir = fx.paths.sdd.join("d/commit-notes");
    std::fs::create_dir_all(&dir).expect("notes folder");
    std::fs::write(dir.join(name), text).expect("note");
}

fn subjects(view: &ChangesView) -> Vec<&str> {
    view.messages.iter().map(|m| m.subject.as_str()).collect()
}

#[test]
fn a_merged_job_carries_its_commit_message() {
    let fx = Fx::new();
    let sha = fx.merge_commit(ID, &[("a.txt", "a\n")]);
    fx.ledger(&format!("Task 1: complete (merge {sha})\n"));
    let view = found(fx.load("merged", None));
    assert_eq!(subjects(&view), [format!("chore(factory): merge job {ID} x")]);
    assert_eq!(view.messages[0].body, format!("Factory-Job: {ID}\n"));
}

#[test]
fn a_waiting_job_carries_its_notes_in_order() {
    let fx = Fx::new();
    let head = fx.commit(Some("factory/x"), &[&fx.main_tip()], &[("a.txt", "a\n")], "wip");
    note(&fx, "round-2.md", "Fix two\n\nround body\n");
    note(&fx, "task-10.md", "Ten\n\nb\n");
    note(&fx, "task-2.md", "Two\n\nb\n");
    note(&fx, "build.md", "Build\n\nb\n");
    note(&fx, "other.md", "Other\n\nb\n");
    let view = found(fx.load("needs-human", Some(&head)));
    assert_eq!(subjects(&view), ["Build", "Two", "Ten", "Fix two"]);
    assert_eq!(view.messages[3].body, "round body");
}
```

| Test | Setup | Assert |
|---|---|---|
| `a_note_outside_the_jobs_folder_is_skipped` (`#[cfg(unix)]`) | waiting job; `task-1.md` is a symlink to a note file in `fx.dir`; `task-2.md` is normal with subject `Two` | `subjects == ["Two"]` |
| `a_large_note_is_skipped` | `task-1.md` of 16 * 1024 + 1 bytes, `task-2.md` `Two`, `task-3.md` empty | `subjects == ["Two"]` |
| `a_large_merge_body_is_cut` | merge commit whose body is `é` repeated 10_000 times before the trailer | body ends with `\n(cut)` and `body.len() <= 16 * 1024 + 6` |
| `an_already_there_job_has_no_message` | ledger has the already-there line | `messages.is_empty()` |

For the merged cases build the large message with `fx.commit`, keeping the `Factory-Job` line last. The trailer check reads the whole message, before any cut.

- [ ] **Step 3: Run** `cargo test -j4 --manifest-path dashboard/Cargo.toml changes`. Expected: compile failure, `no field 'messages' on type 'ChangesView'`.

- [ ] **Step 4: Implement** in `dashboard/src/changes.rs`:
  - `const NOTE_BYTES: u64 = 16 * 1024;` and `const NOTES_MAX: usize = 20;`
  - `fn merge_message(message: &str) -> MessageView`: subject is the first line, body is the rest without leading blank lines, cut at a char boundary at `NOTE_BYTES` with `\n(cut)` appended.
  - `fn note_messages(paths: &Paths, board: &Board, id: &str) -> Vec<MessageView>`: get the folder with `job_file(paths, board, id, "commit-notes")`; order `build.md`, `task-N.md` by number, `round-N.md` by number; read a file only when its canonical path is inside the canonical `paths.sdd`, it is a regular file and it is at most `NOTE_BYTES`; parse with `factory_core::CommitNote::from_file_text`; keep at most `NOTES_MAX`.
  - Fill `messages` in `merged` and `load_changes` (branch); empty for already-there.

- [ ] **Step 5: Run** `cargo test -j4 --manifest-path dashboard/Cargo.toml`, `cargo clippy -j4 --manifest-path dashboard/Cargo.toml --all-targets -- -D warnings` and `cargo fmt --manifest-path dashboard/Cargo.toml -- --check`. Expected: all pass, six new tests.

### Task 2: Unchanged lines and changed words

**Files:**
- Modify: `dashboardv1/src/lib/patch.ts`
- Test: `dashboardv1/tests/patch.spec.ts`

**Interfaces:**
- Produces: `PatchLine` gets `gap?: number` (hunk lines: unchanged lines of the new file before this hunk, 0 for none), `context?: string` (hunk lines: trimmed text after the second `@@`), `mark?: [number, number]` (add and del lines: start and end index of the changed part of `text`). `parsePatch(patch: string): PatchLine[]` fills all three.

- [ ] **Step 1: Read** `dashboardv1/src/lib/patch.ts` and its spec.

- [ ] **Step 2: Write the failing tests**:

```ts
it("a_hunk_knows_its_unchanged_lines", () => {
  const lines = parsePatch("@@ -5 +5 @@ fn a() {\n-a\n+b\n@@ -40,2 +40,2 @@\n x\n y\n");
  const hunks = lines.filter((l) => l.kind === "hunk");
  expect(hunks.map((l) => [l.gap, l.context])).toEqual([
    [4, "fn a() {"],
    [34, ""],
  ]);
});

it("the_changed_words_of_a_pair_are_marked", () => {
  const lines = parsePatch("@@ -1 +1 @@\n-let total = count(a);\n+let total = sum(a);\n");
  const [del, add] = lines.filter((l) => l.kind !== "hunk");
  expect(del?.text.slice(...(del.mark ?? [0, 0]))).toBe("count");
  expect(add?.text.slice(...(add.mark ?? [0, 0]))).toBe("sum");
});
```

| Test | Patch body after `@@ -1 +1 @@` | Assert |
|---|---|---|
| `uneven_runs_have_no_word_marks` | `-a x`, `+a y`, `+a z` | no line has `mark` |
| `runs_apart_are_not_paired` | `-v = 1`, ` keep`, `+v = 2` | no line has `mark` |
| `an_indent_change_marks_only_the_indent` | `-  go();`, `+    go();` | the add line's marked text is `    ` and the del line's is `  ` |
| `lines_with_nothing_in_common_have_no_marks` | `-alpha`, `+beta` | no line has `mark` |
| `a_very_long_pair_has_no_marks` | two lines of 501 characters that differ in the last one | no line has `mark` |

Also: a patch that starts `@@ -0,0 +1,2 @@` or `@@ -1 +1 @@` has `gap` 0 (assert inside `a_hunk_knows_its_unchanged_lines`). Keep the existing tests passing.

- [ ] **Step 3: Run** `bun run --cwd dashboardv1 test tests/patch.spec.ts`. Expected: the new tests fail on `undefined`.

- [ ] **Step 4: Implement.** Gap is the new start minus the line after the previous hunk's last new line (minus 1 for the first hunk), never below 0. Split lines with `/\s+|\w+|[^\s\w]/g`; drop the common first and last words and mark what is left. Pair only a `del` run directly followed by an `add` run of the same length. No mark when the two share no word other than spaces, or a line is over 500 characters.

- [ ] **Step 5: Run** the same command. Expected: PASS, seven new tests.

### Task 3: The review page

**Files:**
- Create: `dashboardv1/src/features/changes/CommitMessage.tsx`
- Modify: `ChangesDrawer.tsx`, `DiffView.tsx`, `FileList.tsx` in the same folder, `dashboardv1/src/api/schemas.ts`, `dashboardv1/src/api/types.ts`, `dashboardv1/src/styles/index.css`, `docs/reference/software-factory.md`
- Test: `dashboardv1/tests/changes-drawer.spec.tsx`, `dashboardv1/tests/e2e/changes.e2e.ts`

**Interfaces:**
- Consumes: `messages: {subject, body}[]` from Task 1; `PatchLine.gap`, `.context`, `.mark` from Task 2.
- Produces: `changesSchema.messages` as `lenientList` of `{subject: text, body: text.catch("")}`; `CommitMessage({ messages, source })`; `DiffView({ file, folded, onToggle })`.

- [ ] **Step 1: Read** the four components, `changes-drawer.spec.tsx`, `lib/copy.ts`, `ui/toaster` as `CopyChip.tsx` uses them, and spec sections 2 to 5.

- [ ] **Step 2: Write the failing tests.** Rewrite the tests that expect one file at a time (`it_lists_the_files_and_selects_the_first`, `a_click_and_the_arrows_move_the_selection`, `the_diff_lines_keep_their_marks_and_numbers`, `binary_and_cut_files_say_so`) for stacked sections, and add:

```tsx
it("every_file_is_shown", async () => {
  stubApi(() => reply(200, MERGED));
  render(drawer());
  await screen.findByText("2 files");
  expect(screen.getByText("first b")).toBeTruthy();
  expect(screen.getByText("new a")).toBeTruthy();
  expect(screen.queryByText(/^@@/)).toBeNull();
});

it("large_and_deleted_files_start_folded", async () => {
  const large = { ...FILE_B, path: "big.rs", added: 401 };
  const gone = { ...FILE_A, path: "gone.rs", status: "deleted" };
  stubApi(() => reply(200, { ...MERGED, files: [large, gone] }));
  render(drawer());
  await screen.findByText("2 files");
  expect(screen.queryByRole("table")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Show big.rs" }));
  expect(screen.getByRole("button", { name: "Hide big.rs" })).toBeTruthy();
  expect(screen.getByRole("table")).toBeTruthy();
});
```

| Test | Setup | Assert |
|---|---|---|
| `choosing_a_folded_file_unfolds_it` | the `large` file above and `FILE_A`; click its option | its lines are shown and it has `aria-selected="true"` |
| `the_commit_message_is_on_top` | `messages: [{subject: "feat: x", body: "why"}]` | both texts shown, before the first file path in document order |
| `a_long_body_can_be_expanded` | body of 12 lines | `Show more` button; after a click, `Show less` |
| `a_waiting_job_says_the_notes_are_not_the_final_message` | `source: "branch"`, two messages | `Not merged yet. These are the builders' notes. The commit message is written at merge.` and both subjects |
| `markup_in_a_message_is_shown_as_text` | body `<img src=x>` | the text is found and no `img` exists |
| `a_reply_without_messages_still_shows_the_files` | `MERGED` as it is | `new a` shown, no `Show more` |
| `a_divider_counts_the_unchanged_lines` | patch `@@ -5 +5 @@ fn a()\n-a\n+b\n` | `4 unchanged lines fn a()` |
| `renamed_and_mode_only_files_say_so` | `patch: ""` with status `renamed`, then `modified` | `Renamed, no line changes` and `No line changes` |
| `copy_path_copies_the_path` | stub `navigator.clipboard.writeText` | called with `src/a.rs` |
| `fold_state_starts_fresh_for_each_job` | render job 148, fold a file, rerender with job 149 | the file is unfolded |

- [ ] **Step 3: Run** `bun run --cwd dashboardv1 test tests/changes-drawer.spec.tsx`. Expected: the new tests fail.

- [ ] **Step 4: Implement** from spec sections 2 to 5:
  - The body is a two-column grid as today. The right column scrolls and holds `CommitMessage`, then one `section` per file in list order with `content-visibility: auto` and a sticky header.
  - Fold state lives in the drawer body, keyed by path, and the body is keyed by `jobId`. A file starts folded when `status === "deleted"` or `added + removed > 400`. The fold button is named `Hide <path>` or `Show <path>`, and a folded header says `<n> changed lines`.
  - A click or arrow key in the list unfolds the file and calls `scrollIntoView?.({ block: "start" })`. An `IntersectionObserver`, only when it exists, selects the top section in view.
  - The table is `w-full table-fixed` with `whitespace-pre-wrap` and `[overflow-wrap:anywhere]` on the text cell. Keep the two number columns and the mark column.
  - A hunk with `gap > 0` is one divider row `<gap> unchanged lines` plus `context`; with `gap` 0 it draws nothing.
  - The marked part is a `<span>` with a stronger tint, from `--color-success-strong` and `--color-destructive-strong` defined in `index.css` with `color-mix` (not in `tokens.css`).
  - `FileList` loses the size bar. Change the panel sentence in `docs/reference/software-factory.md` to match.

- [ ] **Step 5: Update** `tests/e2e/changes.e2e.ts`: the stub gets one message, and the test asserts the subject, both files' lines, no console violation, and that the diff column does not scroll sideways (`scrollWidth <= clientWidth`), in light and dark.

- [ ] **Step 6: Run** `bun run --cwd dashboardv1 test`, `bun run --cwd dashboardv1 typecheck`, `bun run --cwd dashboardv1 lint` and `bun run --cwd dashboardv1 build`. Expected: all pass.

Next plan: none
