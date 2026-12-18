# Dashboard React 3: shell, forms and dialogs

> **Spec:** docs/superpowers/specs/2026-12-18-dashboard-shadcn-react-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** The new page has the header, status pill, announcer, budget strip, banner, project tabs, the New job panel, the action dialog with real writes, the park dialog, the toast and the commands panel.

**Commit:** feat(dashboard): add React shell and dialogs

**Architecture:** `App.tsx` composes feature components over the hooks and rules from plan 02. shadcn parts (Tabs, Alert, Dialog, Collapsible, Input, Checkbox, Button, Badge, Sonner) carry the interaction and the dashboard tokens carry the look. Layout and spacing copy `dashboard.css`.

**Tech Stack:** React 19, shadcn, Tailwind v4, TanStack Query, Vitest with Testing Library.

## Global Constraints

- Plan 01 and plan 02 constraints still hold.
- Look: same colours, fonts and layout as `dashboard/static/dashboard.css`; shadcn component shapes may differ slightly. Never add a shadcn theme or a new font.
- Keep the accessibility pieces: an `aria-live="polite"` `role="status"` announcer, a status pill with the connecting, live, stale and error states, dialogs with labelled titles, and a budget strip that is hidden with no limit or on error.
- Budget strip turns amber from 80% and red at 100% with the text "New runs are waiting". Its text is built from numbers and a fixed phrase only.
- The selected project is kept in `sessionStorage` under the key `factory-project`.
- Write buttons are disabled while a write runs. The only write routes are create job, approve, rework, retry and cancel.
- The page title is "Rocket Factory". The token is never read, stored or logged by the frontend.

## Review Focus

1. The API is down at load. The user expects the pill to say it is connecting or in error, and no crash. Pinned by `an_unreachable_api_shows_the_error_state`.
2. A disabled project in home mode. The user expects its reason and an empty board. Pinned by `a_disabled_project_shows_its_reason`.
3. A rework note that is empty, has a line break or is over 200 characters. The user expects the dialog to refuse it. Pinned by `a_bad_rework_note_is_refused`.
4. A cancel on a job with a live lease. The user expects the Force box to be needed. Pinned by `cancel_needs_force_for_a_live_lease`.
5. The budget at exactly 80% and 100%. Pinned by `the_budget_strip_changes_colour_at_80_and_100`.

## File Structure

| File | Responsibility |
|---|---|
| `dashboardv1/src/App.tsx`, `main.tsx` | composition, providers, mode and project selection |
| `dashboardv1/src/features/header/` | title, version label, status pill, announcer |
| `dashboardv1/src/features/budget/`, `banner/`, `projects/` | budget strip, error banner, tabs and project note |
| `dashboardv1/src/features/new-job/`, `actions/`, `park/` | New job panel, confirm dialog with writes, park dialog |
| `dashboardv1/src/features/commands/` | commands panel and click-to-copy |
| `dashboardv1/src/ui/` | shadcn parts: `button`, `input`, `checkbox`, `badge`, `alert`, `collapsible` added |

---

### Task 1: Header, banner, budget and project tabs

**Files:**
- Create: `dashboardv1/src/features/header/*`, `budget/*`, `banner/*`, `projects/*`, matching tests
- Modify: `dashboardv1/src/App.tsx`

**Interfaces:**
- Consumes: `useMode`, `useProjects`, `useState`, `useBudget`, `useVersion`, `utcText`, `versionLabel`.
- Produces: `<Header status={...} version={...}/>`, `<BudgetStrip usage={...}/>`, `<ErrorBanner error={...} onDismiss/>`, `<ProjectTabs projects selected onSelect/>`, `<ProjectNote project/>`; `useSelectedProject(): [string | null, (name: string) => void]` (restores from `sessionStorage`, falls back to the first project by name through the old `selectProject` rule).

- [ ] **Step 1: Write the failing tests:** `an_unreachable_api_shows_the_error_state`, `a_disabled_project_shows_its_reason`, `the_budget_strip_changes_colour_at_80_and_100`, `the_budget_strip_is_hidden_without_a_limit`, `the_selected_tab_survives_a_reload` and `the_version_label_turns_amber_when_versions_differ`. Port the cases of `projects.test.js` for `renderProjectTabs`, `selectProject`, `renderProjectNote` and `budgetStrip`.
- [ ] **Step 2: Run** `bun run test header budget projects` and expect FAIL.
- [ ] **Step 3: Implement** the components above. Tabs use the shadcn Tabs with the old tab labels and roles. The banner is a shadcn Alert with the code text and a Dismiss button. Copy the spacing and the pill dot from `dashboard.css` (`.top`, `.status`, `.budget`, `.banner`, `.project-tabs`).
- [ ] **Step 4: Run** `bun run typecheck && bun run lint && bun run test`. Expected: PASS.

### Task 2: New job panel and the action dialog

**Files:**
- Create: `dashboardv1/src/features/new-job/*`, `actions/*`, matching tests
- Modify: `dashboardv1/src/App.tsx`

**Interfaces:**
- Consumes: `buildCreateBody`, `buildReworkBody`, `buildWaiveBody`, `buildOverrideBody`, `buildCancelBody`, `dialogView`, `jobPathFor`, `postApi`, `ApiError`.
- Produces: `<NewJobPanel project onCreated/>` (fields: spec path, plans folder, model, slug, Run now, Run as series, One job; the model field stays), `<ActionDialog request={{kind, job, project}} onClose onDone/>`, `useWrite(): { run(work): Promise<void>; busy: boolean; error: ApiError | null }`.

- [ ] **Step 1: Write the failing tests:** `a_bad_rework_note_is_refused`, `cancel_needs_force_for_a_live_lease`, `create_sends_the_body_the_old_page_sent` (compare with `buildCreateBody` output for the same form), `a_write_error_shows_its_code_in_the_dialog`, `the_buttons_are_disabled_while_a_write_runs`, `the_new_job_panel_is_hidden_in_a_disabled_project`, `retry_posts_without_a_dialog_and_toasts_queued`.
- [ ] **Step 2: Run** `bun run test new-job actions` and expect FAIL.
- [ ] **Step 3: Implement** with shadcn Collapsible for the panel and Dialog for the confirm. Port `startAction` and `runWrite` from `app.js` lines 431 to 560 (including the `api_timeout` wording and the refresh of the state after success).
- [ ] **Step 4: Run** `bun run typecheck && bun run lint && bun run test`. Expected: PASS.

### Task 3: Park dialog, toast and commands panel

**Files:**
- Create: `dashboardv1/src/features/park/*`, `commands/*`, `dashboardv1/src/lib/copy.ts`, matching tests
- Modify: `dashboardv1/src/App.tsx`

**Interfaces:**
- Consumes: `usePark`, `parkKindLabel` and park helpers ported into `lib/park.ts` (`parkKindClass`, `markLines`, `PARK_RED`, `PARK_HIT`).
- Produces: `<ParkDialog project jobId onClose onRetry/>` (the "Try again" button shown when the job can retry, which calls `onRetry`), `<CommandsPanel/>`, `copyText(text: string): Promise<boolean>` (clipboard API with the old `legacyCopy` fallback), `toast(message: string)` through Sonner.

- [ ] **Step 1: Write the failing tests:** port the park cases of `board.test.js` (`parkKindLabel`, `parkKindClass`, `markLines`, `renderParkPart`) as `park.test.ts`; add `a_park_404_shows_plain_text`, `try_again_in_the_park_dialog_posts_a_retry`, `copy_shows_a_toast`, `the_commands_list_matches_the_old_page` (six commands, same descriptions).
- [ ] **Step 2: Run** `bun run test park commands` and expect FAIL.
- [ ] **Step 3: Implement.** Park text renders as React nodes with the same hit marking, never as HTML. Remove the spike page and its test data from plan 01's `App.tsx`.
- [ ] **Step 4: Run** `bun run typecheck && bun run lint && bun run test && bun run test:e2e`. Expected: PASS, no CSP violations.

Next plan: docs/superpowers/plans/2026-12-18-dashboard-shadcn-react/plan-04-board-and-cards.md
