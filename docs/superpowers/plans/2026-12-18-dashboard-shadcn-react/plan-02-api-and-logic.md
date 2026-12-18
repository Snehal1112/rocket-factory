# Dashboard React 2: typed API client and the pure decision logic

> **Spec:** docs/superpowers/specs/2026-12-18-dashboard-shadcn-react-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** `dashboardv1` has typed, lenient payload schemas, an API client with mode detection and error mapping, and every pure rule of today's dashboard ported to TypeScript with its old tests.

**Commit:** feat(dashboard): port API and rules to TypeScript

**Architecture:** `src/api/` holds Zod schemas that tolerate missing and unknown fields, a fetch client, and TanStack Query hooks that poll at today's intervals. `src/lib/` holds the rules from `board.js` and `projects.js` as plain functions with no React. Behaviour is copied from the old code, and the old test cases port to Vitest with the same names.

**Tech Stack:** TypeScript strict, Zod, TanStack Query, Vitest.

## Global Constraints

- Everything in plan 01's constraints still holds (Bun only, pinned versions, short comments that end with a period, no emojis, file names without `csp`, `auth`, `secret` or `trust`).
- Payload contracts do not change. A missing or empty value is an empty view. Unknown fields are ignored and unknown or bad optional values are dropped, never thrown.
- Errors from the API are `{"error":{"code","message"}}`. Dashboard-own codes are `token_missing`, `token_rejected`, `api_unreachable`, `api_timeout`, `api_error`, `forbidden`, `unsupported_media_type`.
- Poll intervals: state 1000 ms, version 60000 ms. The dashboard server ends a write at 70 s and answers `api_timeout`; the browser sets no abort. A write is never retried, and `api_timeout` says it may have completed.
- Rework notes are one line, at most 200 characters. Slug matches `^[a-z0-9][a-z0-9-]{0,63}$`, model matches `^[A-Za-z0-9._-]{1,64}$`, paths must be absolute.
- Retry is a write route in home mode (`POST api/projects/<project>/jobs/<id>/retry`, success text "Queued a retry of job <id>") and also a copyable `factory retry <id>` chip. `jobPathFor` accepts approve, retry, rework and cancel.
- The old files `dashboard/static/*.js` and `dashboard/tests/*.test.js` are read only.

## Review Focus

1. A board from an older factory with no `stage_history`, `series`, `gates` or `provider`. The user expects the card to render with those parts absent. Pinned by `an_old_board_parses_with_defaults`.
2. A reply arriving after the user switched project tabs. The user expects it to be dropped. Pinned by `a_reply_for_another_project_is_dropped`.
3. A write the server ends with `api_timeout`. The user expects that code shown and no second request. Pinned by `a_write_timeout_is_not_retried`.
4. An unknown stage on a job. The user expects a stray column, not a crash. Pinned by `an_unknown_stage_goes_to_the_stray_group`.
5. Approving a needs-human job whose code review is missing. The user expects factoryd's 409 shown as an error and no `without_review` in the body. Pinned by `approve_never_sends_without_review`.

## File Structure

| File | Responsibility |
|---|---|
| `dashboardv1/src/api/schemas.ts`, `types.ts` | Zod schemas and the types inferred from them: state view, job, spec card, draft card, park view, project, budget usage, version |
| `dashboardv1/src/api/client.ts` | `fetch` wrapper, mode detection, error mapping, write calls |
| `dashboardv1/src/api/hooks.ts` | TanStack Query hooks for state, projects, budget, version, park |
| `dashboardv1/src/lib/actions.ts` | action buttons, retry chips, approve rules, dialog views and request bodies |
| `dashboardv1/src/lib/format.ts` | ages, stamps, token counts, UTC text, version text, truncation |
| `dashboardv1/src/lib/board.ts` | stage grouping and ordering, merged limit, review state, task status, round pips |
| `dashboardv1/src/lib/cost.ts` | estimate lines, role bars, trend rows |
| `dashboardv1/tests/` | ported unit tests and recorded payloads in `tests/fixtures/` |

---

### Task 1: Schemas, client and hooks

**Files:**
- Create: `dashboardv1/src/api/schemas.ts`, `types.ts`, `client.ts`, `hooks.ts`, `dashboardv1/tests/api.test.ts`, `dashboardv1/tests/fixtures/*.json`

**Interfaces:**
- Produces: `StateView`, `Job`, `SpecCard`, `DraftCard`, `ParkView`, `Project`, `BudgetUsage` types; `parseState(input: unknown): StateView`; `detectMode(): Promise<"root" | "home">` (404 on `GET /api/projects` is root); `class ApiError { code: string; message: string; status: number }`; `errorText(data: unknown, status: number): string`; `postApi(path: string, body?: unknown): Promise<unknown>` (JSON, no browser abort, passes the server's error code through, maps `unauthorized` and the codes above); `acceptReply(startedFor: string | null, selected: string | null): boolean`; hooks `useMode()`, `useProjects()`, `useState(project)`, `useBudget()`, `useVersion()`, `usePark(project, id)`.

- [ ] **Step 1: Record fixtures.** Run `dashboard/tests/seed-demo.sh` into a scratch folder, start the old server on it, and save `GET /api/state` as `fixtures/state-demo.json`. Add `fixtures/state-old.json` (a board with only `id`, `slug`, `stage`, `feature`) and `fixtures/state-unknown.json` (extra fields, a bad `tokens` value and an unknown stage).

- [ ] **Step 2: Write the failing tests** in `api.test.ts`: `an_old_board_parses_with_defaults`, `unknown_fields_are_ignored`, `a_bad_optional_value_is_dropped`, `an_unknown_stage_goes_to_the_stray_group` (here only that `parseState` keeps the stage string), `a_reply_for_another_project_is_dropped`, `a_write_timeout_is_not_retried` (a fake reply with code `api_timeout`; one request only, the code is passed through), `detectMode_is_root_on_404_and_home_on_200`, and one test per error code in `errorText`. Port the cases of `dashboard/tests/projects.test.js` that cover `errorText`, `acceptReply` and the version and budget text helpers; those helpers move to `lib/format.ts` later but their tests belong here until `lib/format.ts` exists.

- [ ] **Step 3: Run** `bun run test` and expect FAIL.

- [ ] **Step 4: Implement** the signatures above. Schemas use `.catch(undefined)` on optional fields so a bad value is dropped. The hooks use `refetchInterval` 1000 for state and 60000 for version, and key every query by project name so a tab switch cannot show another project's data.

- [ ] **Step 5: Run** `bun run typecheck && bun run lint && bun run test`. Expected: PASS.

### Task 2: Job decision rules

**Files:**
- Create: `dashboardv1/src/lib/actions.ts`, `dashboardv1/tests/actions.test.ts`

**Interfaces:**
- Consumes: `Job` from `api/types.ts`.
- Produces: `jobActions(job: Job): Action[]` with `type Action = "approve" | "rework" | "cancel" | "retry"`; `canRetry(job)`, `retryApprove(job)`, `retryRework(job)`, `approveBlocked(job)`, `approveCommand(job)`, `reviewMissing(job)`, `openChanges(job)`, `checksFailed(job)`, `nothingToMerge(job)`, `changesNotice(job)`; `buildCreateBody(form)`, `buildReworkBody(note)`, `buildWaiveBody(reason)`, `buildOverrideBody(reason, blockersOpen)`, `buildCancelBody(reason, force)`, `dialogView(action, id, job)`, `overrideWarning(job)`, `cancelTitle(job)`; `jobPathFor(project: string | null, id: string, action: string): string`.

- [ ] **Step 1: Write the failing tests.** Port every case of `dashboard/tests/projects.test.js` that covers `jobActions`, `dialogBody`, `dialogView`, the `build*Body` functions, `cancelTitle`, `overrideWarning` and `jobPathFor`, and every case of `dashboard/tests/board.test.js` that covers `canRetry`, `retryApprove`, `retryRework`, `approveBlocked`, `approveCommand`, `reviewMissing`, `openChanges`, `checksFailed`, `nothingToMerge` and `changesNotice`. Keep the old test names. Add `approve_never_sends_without_review` (an approve body has no `without_review`, and has `head` when given) and `retry_maps_to_a_write_path` (`jobPathFor("p", "001", "retry")` is `api/projects/p/jobs/001/retry`, and a bad action is null).

- [ ] **Step 2: Run** `bun run test actions` and expect FAIL.

- [ ] **Step 3: Implement** by reading `board.js` lines 17 to 85 and `projects.js` lines 52 to 215 and copying the behaviour exactly, including `KEEPS_REWORK`. Return plain data, never HTML.

- [ ] **Step 4: Run** `bun run typecheck && bun run lint && bun run test`. Expected: PASS.

### Task 3: Formatting, grouping and cost rules

**Files:**
- Create: `dashboardv1/src/lib/format.ts`, `board.ts`, `cost.ts`, and tests `format.test.ts`, `board.test.ts`, `cost.test.ts`

**Interfaces:**
- Produces: in `format.ts` `formatAge(seconds: number): string`, `formatStamp(ts: number): string`, `clock(ts: number): string`, `formatTokens(count: number): string`, `truncate(text: string, max: number): string`, `shortType(agentType: string): string`, `utcText(value: unknown): string`, `versionText`, `versionLabel`; in `board.ts` `STAGES`, `groupByStage(jobs: Job[], specs: SpecCard[], drafts: DraftCard[]): Column[]` (newest first by `stage_since`, drafts first in the spec column, merged limited to `MERGED_LIMIT = 10`, unknown stages in a stray column), `reviewRoles(job)`, `taskStatus(task)`, `roundPips(round, max)`; in `cost.ts` `estimateLine(job)`, `roleBar(roles)`, `trendRows(names, rows)`, `costRow(name, group)`.

- [ ] **Step 1: Write the failing tests** by porting `dashboard/tests/order.test.js` whole, the cases of `board.test.js` that cover the functions above (age and token formatting, review roles, task status, round pips, estimate notes, role classes, trend rows, announcement text), and `provider.test.js`. Keep the old names. `patch.test.js` is not ported, because React replaces the DOM patcher.

- [ ] **Step 2: Run** `bun run test format board cost` and expect FAIL.

- [ ] **Step 3: Implement** by reading `board.js` lines 87 to 260, 400 to 440 and 535 to 700 and copying the rules. Functions return data and strings, never HTML; escaping is React's job.

- [ ] **Step 4: Run** `bun run typecheck && bun run lint && bun run test`. Expected: PASS, and `grep -c "innerHTML" -r dashboardv1/src` prints 0.

Next plan: docs/superpowers/plans/2026-12-18-dashboard-shadcn-react/plan-03-shell-and-dialogs.md
