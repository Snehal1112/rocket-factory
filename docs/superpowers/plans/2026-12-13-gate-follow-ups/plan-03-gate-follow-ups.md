# Gate follow-ups 3: the approve dialog

> **Spec:** docs/superpowers/specs/2026-12-13-gate-follow-ups-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** The dialog shows only what its action needs, its content is tested, and an approve sends the commit the page showed.

**Commit:** fix(dashboard): tidy and test the approve dialog

**Architecture:** Two plain functions in `projects.js` decide what the dialog shows and what it sends. `app.js` copies the result into the page. Only part 3 of the spec is in scope; the API field `head` is already merged.

**Tech Stack:** Plain JavaScript with `node --test`, HTML, CSS.

## Global Constraints

- Code comments are short full sentences that end with a period. No emojis.
- Text from a job reaches the page through `textContent`, never as raw HTML.
- No new dependency, no Rust changes and no `Cargo.toml` changes.
- The texts the dialog shows today stay as they are, except the added period.

## File Structure

| File | Responsibility |
|---|---|
| `dashboard/static/projects.js` | what the dialog shows and sends |
| `dashboard/static/app.js` | copies the values into the page |
| `dashboard/static/dashboard.css` | hides a hidden label |
| `dashboard/README.md` | names the `head` field if it lists the approve body |

## Review Focus

1. The board is redrawn every second, so the job can move while the dialog is open. The body must hold the commit from when it opened. Pinned by `dialogBody sends the commit the dialog opened with`.
2. A job that left the page before the click has no data. The dialog must still open with plain texts. Pinned by `dialogView works without a job`.
3. A stop reason that already ends with `.`, `!`, `?` or `:` must not get a second mark. Pinned by `overrideWarning ends the reason with one mark`.
4. A job with no commit yet must send no `head` key, because the API refuses an empty one. Pinned by `an approve without a commit sends no head`.

---

### Task 1: The dialog

**Files:**
- Modify: `dashboard/static/projects.js`, `dashboard/static/app.js`, `dashboard/static/dashboard.css`, `dashboard/README.md`
- Test: `dashboard/tests/projects.test.js`

**Interfaces:**
- Consumes: the API body fields `head`, `waive_reason` and `override_reason`; `cancelTitle`, `overrideWarning`, `openChanges` and the `build...Body` functions.
- Produces, exported from `projects.js`: `dialogView(action, id, job)`, which returns `{ title, label, submit, warning, force }` for `rework`, `cancel`, `waive` and `override`, and `null` for any other action, so a plain approve opens no dialog. `warning` is an empty string when there is none, and `force` is true for cancel only.
- Produces: `dialogBody(action, { note, force, blockers, head })`, which returns the request body or `{ error }` for those four actions and for `approve`. The three approve actions add `head` when it is a non-empty text. No engine code or port changes.

- [ ] **Step 1: Read** `startAction` and the `act-submit` handler in `app.js`, and the tests of the body functions.

- [ ] **Step 2: Write the failing tests.** `sha` is forty times `a`.

```js
test("dialogView shows force on cancel only", () => {
  const job = { id: "007", stage: "needs-human" };
  for (const action of ["rework", "waive", "override"]) {
    assert.equal(projects.dialogView(action, "007", job).force, false, action);
  }
  assert.equal(projects.dialogView("cancel", "007", job).force, true);
  assert.equal(projects.dialogView("approve", "007", job), null);
});
```

| Test | Assertions |
|---|---|
| `dialogView names the action` | the titles, labels and button texts of the four actions, word for word as `app.js` has them today; `Approve anyway` for override, `Confirm` for the rest |
| `dialogView warns on an override only` | override returns `overrideWarning(job)`; the others return `""` |
| `dialogView works without a job` | with `undefined`, cancel gives `Cancel job 007` and override gives an empty warning |
| `dialogBody sends the commit the dialog opened with` | approve gives `{ head: sha }`; waive with the note `ok` gives `{ waive_reason: "ok", head: sha }`; override with `blockers: true` gives both reasons and `head` |
| `an approve without a commit sends no head` | for the three approve actions and a head of `undefined`, `null` or `""`, the body has no `head` key |
| `rework and cancel never send a head` | `{ note: "fix it" }` and `{ reason: "old", force: true }` |
| `dialogBody passes an error on` | an empty note gives the same `error` as `buildWaiveBody`, `buildOverrideBody` and `buildReworkBody`, and no `head` |
| `overrideWarning ends the reason with one mark` | `checks failed` becomes `checks failed.`; a reason that ends with `.`, `!`, `?` or `:` is unchanged; update the older test that expects no period |
| `a hidden dialog label is hidden by the styles` | `dashboard.css`, read as text, holds `.act-dialog label[hidden] { display: none; }` |

- [ ] **Step 3: Run them to see them fail**

Run: `cd dashboard && node --test`
Expected: FAIL in the new tests, `projects.dialogView is not a function`.

- [ ] **Step 4: Implement.** `startAction` reads the job's `head` once and keeps it next to `actBlockers`. The plain approve posts `dialogBody("approve", { head })`. The submit handler builds every body through `dialogBody`. Put the CSS rule after the two label rules, so it wins.

- [ ] **Step 5: Run the tests**

Run: `cd dashboard && node --test`, then `cargo test -j4 --manifest-path dashboard/Cargo.toml` from the repo root
Expected: PASS, 0 failed.

Next plan: none
