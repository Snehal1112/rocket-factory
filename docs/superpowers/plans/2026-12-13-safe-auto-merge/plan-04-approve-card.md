# Safe auto-merge 4: the card for failed checks

> **Spec:** docs/superpowers/specs/2026-12-13-safe-auto-merge-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** The owner can merge over failed checks from the card, with a reason and a clear warning.

**Commit:** feat(dashboard): approve failed checks with a reason

**Architecture:** The card reads the park kind and the review state that the board already holds. The dialog reuses the waive dialog and sends `override_reason`, plus `waive_reason` when blockers are open. Only section 5 of the spec is in scope; the rule and the API field are already merged.

**Tech Stack:** Plain JavaScript with `node --test`, HTML, CSS.

## Global Constraints

- Run cargo from the repo root with `-j4 --manifest-path dashboard/Cargo.toml`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- Code comments are short full sentences that end with a period. No emojis.
- Text from a job reaches the page through `textContent` or the existing escape helper, never as raw HTML.
- A reason is one line, not empty, with the same length limit as a waive reason.
- No Rust changes and no `Cargo.toml` changes.

## File Structure

| File | Responsibility |
|---|---|
| `dashboard/static/board.js` | the button, the copy command and the gate summary |
| `dashboard/static/projects.js` | the actions, the request body and the warning text |
| `dashboard/static/app.js`, `dashboard.html`, `dashboard.css` | the dialog |

## Review Focus

1. A reason with quotes or HTML reaches the card. It must show as plain text. Pinned by `an override reason is escaped`.
2. The job stopped with open blockers and pending reviews. The card must still offer the approve. Pinned by `open blockers add the waiver to the command`.
3. A failed setup has nothing to merge. The card must offer no approve. Pinned by `failed setup and tampering offer no approve`.

---

### Task 1: The card and the dialog

**Files:**
- Modify: `dashboard/static/board.js`, `projects.js`, `app.js`, `dashboard.html`, `dashboard.css`
- Modify: `dashboard/README.md` if it names the waive dialog
- Test: `dashboard/tests/board.test.js`, `dashboard/tests/projects.test.js`

**Interfaces:**
- Consumes: the API fields `override_reason` and `waive_reason`.
- Produces: in `projects.js` `checksFailed(job)`, `buildOverrideBody(reason, blockersOpen)` and `overrideWarning(job)`, all exported. `board.js` keeps its own copy of `checksFailed`, as it does for `approveBlocked`. No engine code changes.

- [ ] **Step 1: Write the failing tests.** `failed` is a `needs-human` job with `park_kind: "checks-failed"`.

| Test | Assertions |
|---|---|
| `a failed-checks card offers approve anyway` | the button reads `Approve anyway` and has `data-act-override="1"`; the copy command is `factory approve 001 --override "<reason>"` |
| `open blockers add the waiver to the command` | `failed` with a `changes` review and pending roles: the command ends ` --waive "<reason>"`, `approveBlocked` is false, and `jobActions` has `approve` |
| `failed setup and tampering offer no approve` | for both kinds, no approve button and no `factory approve` in the card |
| `buildOverrideBody sends one reason` | `(" flaky ", false)` gives `{ override_reason: "flaky" }`; `true` adds `waive_reason: "flaky"`; an empty reason gives the error `Enter a reason to approve this job.`; two lines and a too long text are refused |
| `overrideWarning says what was not reviewed` | it starts with the job's reason; it adds `The last fix was not reviewed.` when a role has no verdict, and `2 review blockers are still open.` (`1 review blocker is still open.` for one) |
| `a merged card counts failed gates` | 13 pass, 1 fail, 1 waived, 3 not reached give `13 passed · 1 failed · 1 note` |
| `an override reason is escaped` | a detail of `<b>x</b> "y"` renders as text in the row and in the `title` |

- [ ] **Step 2: Run them to see them fail**

Run: `cd dashboard && node --test`
Expected: FAIL in the new tests only.

- [ ] **Step 3: Implement the card.** The button text and the command change only for `checks-failed` in `needs-human`.

- [ ] **Step 4: Implement the dialog.** Add `<p id="act-warning" class="act-warning" hidden></p>` above the field and `<p id="act-error" class="act-error" role="alert"></p>` under it. Both are set with `textContent`. The title is `Approve job <id> with failed checks`, the label `Why merge with failed checks?`, the submit button `Approve anyway`, and the banner after it `Approved job <id> over failed checks`. The other actions keep their texts, get `Confirm` back, and hide the warning. A form error of any action shows in `act-error` instead of the page banner, which the open dialog covers. Opening the dialog clears both.

- [ ] **Step 5: Run the tests**

Run: `cd dashboard && node --test` and `cargo test -j4 --manifest-path dashboard/Cargo.toml`
Expected: PASS, 0 failed.

Next plan: none
