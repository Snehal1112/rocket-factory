# Dashboard React 5: lower panels, parity checks, smoke scripts and docs

> **Spec:** docs/superpowers/specs/2026-12-18-dashboard-shadcn-react-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** The new page is complete (cost panel, trend, agents without a job, log notice), and the checks that prove it matches the old one run: token equality, token leak, CSP, screenshots, smoke scripts, with docs and a dev proxy.

**Commit:** feat(dashboard): finish React page and checks

**Architecture:** The lower panels are custom components over `lib/cost.ts`. Playwright tests start both frontends against the same demo seed (old on one port, new through `--ui v1` on another, after a frontend build and a cargo build that embeds it) and compare them. The smoke scripts gain a mode that runs with `--ui v1` on a build that embeds `dist/`. A Caddyfile and start script document the hot-reload setup.

**Tech Stack:** React 19, Playwright, bash, Caddy (dev only).

## Precondition

Before this plan runs, `bash dashboard/tests/smoke-v1.sh` and `bash dashboard/tests/smoke-home.sh` are in the `dashboard/**` check commands of the project's `project.toml`, so the driver runs them. Without that, nothing would run the Caddy and home-mode checks.

## Global Constraints

- Plans 01 to 04 constraints still hold.
- The old frontend and its tests are not changed. `node --test dashboard/tests/*.test.js` keeps passing.
- The token must not appear in any built asset, any page reply, any header or any log line. Home-mode checks use a known fake token in a scratch factory home, never the real `~/.factory/api.token`.
- Screenshots go to a scratch folder printed by the script, never into git.
- The dev proxy keeps both write checks in force. Caddy first accepts only a loopback `Host` on its own port, lets a write through only when `Origin` equals `http://<that Host>`, and answers 403 otherwise; only then does it rewrite `Host` and `Origin` to the Rust dashboard's address.
- Docs go in `docs/` (reference) and `dashboardv1/README.md`; the root `CLAUDE.md` is not changed.

## Review Focus

1. A project with no costs file. The user expects an empty cost panel, not an error. Pinned by `a_missing_costs_file_shows_an_empty_panel`.
2. The log notice when a log line was skipped. The user expects the notice text from the old page. Pinned by `skipped_lines_show_the_notice`.
3. Dark mode. Every token must match the old page. Pinned by `tokens_match_in_dark`.
4. The fake token searched in every built file. Pinned by `no_built_asset_contains_the_token`.
5. A write through the dev proxy with a foreign `Origin` or `Host`. The user expects 403, while a same-origin write gets the same status as direct. Pinned by `a_foreign_origin_write_through_the_proxy_is_403` and `a_same_origin_write_through_the_proxy_matches_direct` in `smoke-v1.sh`.

## File Structure

| File | Responsibility |
|---|---|
| `dashboardv1/src/features/costs/`, `others/`, `notice/` | cost panel and trend, agents without a job, log notice |
| `dashboardv1/tests/e2e/tokens.e2e.ts`, `leak.e2e.ts`, `policy.e2e.ts`, `parity.e2e.ts` | computed-token equality, token leak, CSP, screenshots |
| `dashboardv1/scripts/screens.ts` | the side-by-side screenshot run |
| `dashboard/tests/smoke-v1.sh` | smoke run with `--ui v1` in root and home mode |
| `dashboardv1/Caddyfile`, `dashboardv1/scripts/dev.sh` | dev proxy and one-line start |
| `dashboardv1/README.md`, `dashboard/README.md`, `docs/reference/software-factory.md` | docs |

---

### Task 1: Cost panel, agents without a job and the notice

**Files:**
- Create: `dashboardv1/src/features/costs/*`, `others/*`, `notice/*`, tests
- Modify: `dashboardv1/src/App.tsx`

**Interfaces:**
- Consumes: `costRow`, `roleBar`, `trendRows`, `estimateLine`, `shortType`, `useState`.
- Produces: `<CostsPanel costs/>` (groups small, medium, complex, all; role bars; trend chart with the old verdict classes fell and rose and the trend marker), `<UnassignedAgents agents now/>`, `<LogNotice state/>`.

- [ ] **Step 1: Write the failing tests:** `a_missing_costs_file_shows_an_empty_panel`, `skipped_lines_show_the_notice`, `a_board_error_shows_the_notice`, `agents_without_a_job_are_listed`, `the_trend_chart_marks_fell_and_rose`. Port the cost, trend and notice cases of `board.test.js`.
- [ ] **Step 2: Run** `bun run test costs others notice` and expect FAIL.
- [ ] **Step 3: Implement** by reading `board.js` lines 535 to 760 and the lower-section code of `app.js` `render`. Bar widths use the style prop, which React applies through the DOM.
- [ ] **Step 4: Run** `bun run typecheck && bun run lint && bun run test`. Expected: PASS.

### Task 2: Parity checks

**Files:**
- Create: `dashboardv1/tests/e2e/tokens.e2e.ts`, `leak.e2e.ts`, `parity.e2e.ts`, `dashboardv1/scripts/screens.ts`
- Modify: `dashboardv1/tests/e2e/policy.e2e.ts`, `server.ts`

**Interfaces:**
- Consumes: `startDashboard()` from plan 01. It gains an option `{ frontend: "old" | "v1"; home?: boolean }` and returns the base URL.
- Produces: `bun run test:e2e` runs all four files; `bun run screens` writes light and dark screenshots of the old and the new page for the stages board, a parked job card, the New job panel, both dialogs, the cost panel and the narrow phone width, and prints the folder.

- [ ] **Step 1: Write the failing tests:** `tokens_match_in_light` and `tokens_match_in_dark` (compare `getComputedStyle(document.documentElement).getPropertyValue` for every token name read from `dashboard.css`, with `colorScheme` forced through Playwright); `no_built_asset_contains_the_token` (walk `dist/`, search for the fake token) and `no_page_reply_or_header_contains_the_token` (home mode with a scratch home); `the_whole_demo_page_runs_without_csp_violations` (load the seeded page, open the park dialog and the action dialog, collect violations); `the_new_page_shows_the_same_job_cards_as_the_old` (same job ids and titles in the same columns).
- [ ] **Step 2: Run** `bun run test:e2e` and expect FAIL until `startDashboard` supports both frontends.
- [ ] **Step 3: Implement** the helper changes and `screens.ts` (Playwright, two pages, `prefers-color-scheme` set per run, widths 1280 and 390).
- [ ] **Step 4: Run** `bun run test:e2e`. Expected: PASS. Then `bun run screens` and write the folder it printed into `dashboardv1/README.md` under "Visual check". The owner reviews those screenshots; the work is not final until they do.

### Task 3: Smoke scripts, dev proxy and docs

**Files:**
- Create: `dashboard/tests/smoke-v1.sh`, `dashboardv1/Caddyfile`, `dashboardv1/scripts/dev.sh`, `dashboardv1/README.md`
- Modify: `dashboard/README.md`, `docs/reference/software-factory.md` (dashboard section), `docs/README.md` if it lists dashboard docs

**Interfaces:**
- Produces: `smoke-v1.sh` that builds `dashboardv1`, rebuilds the dashboard so `dist/` is embedded, starts the server with `--ui v1` and `--root`, and again with `--home` against a stub factoryd the way `smoke-home.sh` does, and checks: `/` is 200 with the CSP header, a hashed asset is 200, `/app.js` is 404, `/api/state` matches the old shape, the fake token is in no reply, a write through the dev proxy with a foreign `Origin` gets 403, one with a foreign `Host` gets 403, and a same-origin write returns the same status as a direct write. `dev.sh` starts Vite and Caddy.

- [ ] **Step 1: Write the script** with the same `pass`, `fail`, `check` helpers as `smoke-home.sh`. The Caddyfile first answers 403 for any request whose `Host` is not `127.0.0.1:<proxy port>` or `localhost:<proxy port>`, and for any method other than GET and HEAD whose `Origin` is not exactly `http://<Host>`. Only then does it send `/api/*` to `127.0.0.1:8765` with `header_up Host 127.0.0.1:8765` and `header_up Origin http://127.0.0.1:8765`, and everything else to Vite.
- [ ] **Step 2: Run** `bun run --cwd dashboardv1 test:e2e`. It checks the page, the CSP and the token in built assets; it does not test the Caddy proxy. The Caddy 403 checks and the home-mode token checks live in `smoke-v1.sh` and `smoke-home.sh`. Do not run `bash` yourself: the owner adds `bash dashboard/tests/smoke-v1.sh` and `bash dashboard/tests/smoke-home.sh` to the `dashboard/**` check commands in `project.toml` before this plan runs, and the driver runs them. Expected: the e2e run passes.
- [ ] **Step 3: Write the docs.** `dashboardv1/README.md`: run in development, build and embed, the `--ui` flag, how the theme rule works, the CSP findings and the visual check. `dashboard/README.md`: the `--ui` flag and the endpoint table for the new frontend. `software-factory.md`: one paragraph in the dashboard section. State that the default stays the old frontend, and that switching is the owner's call.
- [ ] **Step 4: Run** `bun run typecheck && bun run lint && bun run test && bun run test:e2e && bun run build`, then `cargo test -j4 --manifest-path dashboard/Cargo.toml`, `cargo clippy -j4 --manifest-path dashboard/Cargo.toml --all-targets -- -D warnings` and `node --test dashboard/tests/*.test.js`. Expected: all pass.

Next plan: none
