# Dashboard React 4: the board and its cards

> **Spec:** docs/superpowers/specs/2026-12-18-dashboard-shadcn-react-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** The new page shows the summary and the six-column board with job cards, spec cards and interview draft cards that behave like today's.

**Commit:** feat(dashboard): add the board and cards in React

**Architecture:** `features/board/` renders the columns from `groupByStage`. Each card type is its own component with its own test, built from small parts (review chips, task list, token bar, agents, gate strip, copy chips). Cards are custom components on the dashboard tokens; shadcn Badge and Button are used only for chips and action buttons.

**Tech Stack:** React 19, Tailwind v4 on the existing tokens, shadcn Badge and Button, Vitest with Testing Library.

## Global Constraints

- Plans 01 to 03 constraints still hold.
- Behaviour is copied from `dashboard/static/board.js`. Read the named functions before writing each component and keep their rules, class meanings and copy text. Where `board.js` builds HTML, build React nodes; never use `dangerouslySetInnerHTML`.
- Bar widths are set through the DOM style API (a `style` prop that React applies through `element.style`), never as markup or a `<style>` element, because of the CSP.
- Stage vocabulary: spec, build, review, approve, merged, needs-human; unknown stages show in a stray column. Merged shows the 10 newest.
- Gates: a `risk` fail that a later `approve` line of the same round passed or waived is already shown as `waived` by the server; the card does not recompute it.
- Draft cards carry copyable `factory spec resume` and `factory cancel` commands and have no buttons.
- A card never shows a button the rules in `lib/actions.ts` do not allow.

## Review Focus

1. A job with no tasks, no plan and no agents. The user expects a short card, not blanks or errors. Pinned by `a_bare_job_renders_a_short_card`.
2. A job with `has_park`. The user expects the "See what went wrong" button, and the park dialog to open on it. Pinned by `a_parked_job_shows_the_park_button`.
3. A merged job. The user expects every task shown done and no action buttons. Pinned by `a_merged_job_shows_all_tasks_done_and_no_actions`.
4. Tokens above the board total while an agent works. The user expects the larger running total. Pinned by `the_token_bar_uses_the_running_total_when_higher`.
5. A stale draft. The user expects the stale chip and the resume command. Pinned by `a_stale_draft_shows_the_chip_and_commands`.

## File Structure

| File | Responsibility |
|---|---|
| `dashboardv1/src/features/board/Board.tsx`, `Summary.tsx`, `Column.tsx` | summary line, six columns, stray column, Merged limit |
| `dashboardv1/src/features/cards/JobCard.tsx` | job card composition and action row |
| `dashboardv1/src/features/cards/parts/` | `ReviewChips`, `TaskList`, `TokenBar`, `Agents`, `GateStrip`, `CopyChip`, `Chips` (series, provider, issue, spec), `Durations`, `Estimate` |
| `dashboardv1/src/features/cards/SpecCard.tsx`, `DraftCard.tsx` | series card with per-plan rows, interview draft card |
| `dashboardv1/tests/cards/` | one test file per component |

---

### Task 1: Board, summary and the core job card

**Files:**
- Create: `dashboardv1/src/features/board/*`, `cards/JobCard.tsx`, `cards/parts/{ReviewChips,TaskList,TokenBar,Durations,CopyChip}.tsx`, tests
- Modify: `dashboardv1/src/App.tsx`

**Interfaces:**
- Consumes: `groupByStage`, `reviewRoles`, `taskStatus`, `roundPips`, `formatAge`, `formatTokens`, `jobActions`.
- Produces: `<Board state={StateView} project onAction onPark/>`, `<JobCard job now onAction onPark/>`, `<CopyChip command/>` (click copies and toasts), `<TokenBar job/>`.

- [ ] **Step 1: Write the failing tests:** `a_bare_job_renders_a_short_card`, `a_merged_job_shows_all_tasks_done_and_no_actions`, `the_token_bar_uses_the_running_total_when_higher`, `review_chips_show_each_state` (pending, running, pass, changes, skipped, failed), `the_round_is_shown_against_the_maximum`, `the_summary_counts_each_stage`, `the_merged_column_shows_the_ten_newest`, `an_unknown_stage_gets_a_stray_column`. Port the render cases of `board.test.js` for `renderJob`-level behaviour (plan title, goal, task states, durations).
- [ ] **Step 2: Run** `bun run test cards board` and expect FAIL.
- [ ] **Step 3: Implement** by reading `board.js` lines 87 to 260, 347 to 440 and 860 to 1040. Copy the column order and headings.
- [ ] **Step 4: Run** `bun run typecheck && bun run lint && bun run test`. Expected: PASS.

### Task 2: Job card actions, agents, gates and estimate

**Files:**
- Create: `dashboardv1/src/features/cards/parts/{Agents,GateStrip,Chips,Estimate}.tsx`, tests
- Modify: `dashboardv1/src/features/cards/JobCard.tsx`

**Interfaces:**
- Consumes: `agentLine` helpers ported into `lib/format.ts`, `estimateLine`, `jobActions`, `canRetry`, `retryApprove`, `retryRework`, `approveCommand`.
- Produces: `<Agents agents now/>` (running, stale, done), `<GateStrip gates/>` (18 gates in card order, marks for pass, fail, waived, skipped, not-reached, interrupted), `<Estimate job/>`, `<Chips job specs/>`; the action row renders buttons for the allowed actions (approve, retry, rework, cancel; retry first when allowed) that call `onAction`, and copy chips for `factory retry <id>` and the conditional approve and rework commands.

- [ ] **Step 1: Write the failing tests:** `a_parked_job_shows_the_park_button`, `needs_human_shows_approve_rework_and_cancel`, `retry_shows_a_button_and_a_copy_chip`, `retry_posts_and_toasts_queued`, `the_approve_button_reads_approve_anyway_when_blocked`, `an_agent_silent_for_ten_minutes_shows_stale`, `a_waived_gate_is_marked_waived`, `a_job_without_a_gate_record_hides_the_strip`, `the_estimate_line_matches_the_old_text`. Port the agent, gate, chip and estimate cases of `board.test.js`.
- [ ] **Step 2: Run** `bun run test cards` and expect FAIL.
- [ ] **Step 3: Implement** by reading `board.js` lines 136 to 200, 360 to 400, 556 to 600 and the gate and park-button parts of the card renderer.
- [ ] **Step 4: Run** `bun run typecheck && bun run lint && bun run test`. Expected: PASS.

### Task 3: Spec cards and draft cards

**Files:**
- Create: `dashboardv1/src/features/cards/SpecCard.tsx`, `DraftCard.tsx`, tests
- Modify: `dashboardv1/src/features/board/Column.tsx`

**Interfaces:**
- Consumes: `SpecCard`, `DraftCard` types, `CopyChip`.
- Produces: `<SpecCardView spec/>` (title, goal, per-plan rows with the states waiting, building, review, needs-human, merged, cancelled), `<DraftCardView draft/>` (stage, stale chip, issue chip, "Why" detail, copy chips for `factory spec resume` and `factory cancel`); the spec column lists drafts first, then spec and job cards newest first by `stage_since`.

- [ ] **Step 1: Write the failing tests:** `a_stale_draft_shows_the_chip_and_commands`, `a_draft_has_no_buttons`, `a_spec_card_lists_each_plan_state`, `the_spec_column_puts_drafts_first`. Port the spec-card and draft-card cases of `board.test.js`.
- [ ] **Step 2: Run** `bun run test cards` and expect FAIL.
- [ ] **Step 3: Implement** by reading `board.js` lines 259 to 345 (`SPEC_ROW`, `renderSpecCard`, `DRAFT_STAGES`, `renderDraftCard`).
- [ ] **Step 4: Run** `bun run typecheck && bun run lint && bun run test`. Expected: PASS.

Next plan: docs/superpowers/plans/2026-12-18-dashboard-shadcn-react/plan-05-panels-and-checks.md
