# Dashboard: React and shadcn frontend

Status: draft for review. Nothing here is built. It supersedes `2026-10-18-dashboardv1-react-frontend-design.md` where the two differ (see "Changes from the 2026-10-18 draft"); everything that draft says and this one does not change still holds.

## Goal

The factory dashboard gets a React and TypeScript frontend built on shadcn components that keeps today's theme, fonts, layout and features, and the Rust server can serve it next to the old page.

## Intent

The dashboard frontend (`dashboard/static/`: `app.js`, `board.js`, `projects.js`, `patch.js`, `dashboard.css`, `dashboard.html`) renders screens as HTML strings from global scripts, with no types and no build step. It is hard to change, and the planned draft cards will add more screens. The goal is a React and TypeScript frontend built on shadcn components that looks and behaves like today's page, so later work is easy and the owner sees no redesign.

## Goals

- Feature parity with today's dashboard in both modes (`--root` and `--home`). The acceptance list is what `dashboard/static/` does today, with the 2026-10-18 "Parity checklist" as a starting point only, because it is stale. It misses the interview draft cards (`renderDraftCard` in `board.js`: stages, stale chip, issue chip, "Why" detail, copyable `factory spec resume` and `factory cancel` commands, no buttons) and the retry logic (`canRetry`, `retryApprove`, `retryRework`, `KEEPS_REWORK`). Both are ported as they behave now. The builder reads `board.js` and `projects.js` to complete the list.
- Same colours, same fonts, same layout, light and dark. shadcn component shapes (corners, focus rings, dialog chrome, button padding) may differ slightly from today where the owner's rule applies: same look, not pixel-identical.
- Polling stays the update mechanism, as today.
- Types for every payload, so a contract change breaks the build.
- Pure decision functions (action buttons, review state, stage grouping) live apart from components.

## Non-goals

- No redesign, no new screens, no new features.
- No live push from `factoryd`, no new Rust route for an event stream (moved to a follow-up issue, my call).
- No change to the board JSON, the ledger, `factoryd`'s API, the dashboard's error codes or any `/api/*` response.
- No removal or edit of `dashboard/static/`. The old frontend stays the default until the owner switches.
- No server-side rendering, no Node or Bun requirement at runtime.

## Anti-goals

- A theme the owner did not have: shadcn's default palette, a generated theme, or a new font appearing anywhere.
- A frontend that ever holds, logs or can read the API token.
- Loosening the CSP to make a library work.
- Components that look right in light mode and wrong in dark, or the reverse.

## Constraints

1. The token never reaches the browser. The Rust dashboard injects it from `<home>/api.token`. A check greps every built asset for it, and the existing smoke scripts keep grepping `/`, `/app.js`, `/projects.js` and `/api/projects` for the old frontend.
2. CSP stays `default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'` (`dashboard/src/server.rs`, `CSP`). No inline script, no external fonts, scripts or requests. `style-src` falls back to `default-src 'self'`, so inline `style` attributes written in HTML are blocked, while styles set through the DOM style API are allowed. Today's bar widths use the DOM API for this reason. Radix and shadcn set inline styles for positioning through the DOM, which the CSP allows, but the first spike must prove it in a browser with the CSP header on, for Dialog, Tabs and the toast. If a component only works with an inline `<style>` element or attribute in markup, it is replaced, not allowed.
3. Writes are `POST` with `Content-Type: application/json`, an `Origin` equal to `http://<Host>`, a loopback Host, and a body of at most 64 KiB. Only five write routes exist: create job, approve, rework, retry and cancel (the browser calls `POST api/projects/<project>/jobs/<id>/<action>` in home mode). Writes can take 70 s: the dashboard server ends a write at 70 s with `api_timeout`, the browser sets no abort of its own, and the page never retries after `api_timeout`.
4. Mode is detected at runtime: `GET /api/projects` is 404 in root mode and 200 in home mode.
5. Data contracts stay as they are: `StateView`, job, spec card, draft card, `ParkView`, and errors as `{"error":{"code","message"}}`. A missing or empty file is an empty view. A park 404 is plain text. Unknown and missing optional fields are tolerated.
6. Stage vocabulary: spec, build, review, approve, merged, needs-human. Unknown stages go in a stray column.
7. Action rules are `baseActions` and `jobActions` in `dashboard/static/projects.js`, ported exactly: needs-human gives approve, rework and cancel; approve gives approve and cancel; merged and cancelled give none; everything else gives cancel only; a needs-human job with a resume stage gives retry first, with rework or approve beside it by park kind (`KEEPS_REWORK`). Retry is a write route (`POST .../retry`, home mode only): the card shows a Retry button, the park dialog shows a "Try again" button, and the copyable `factory retry <id>` chip, with the conditional approve and rework chips of `retryApprove` and `retryRework`, stays beside them as today. An approve body is `{}` plus the `head` commit the dialog was opened on (and the waive or override fields of `buildWaiveBody` and `buildOverrideBody`); the page never sends `without_review`. When the code review is missing, factoryd answers 409 and the page shows it as an error, as today; the `--without-review` command is only a copy chip. Rework notes are one line, at most 200 characters. Cancel takes `reason` and `force`.
8. Accessibility stays: an aria-live announcer, a status pill with stale and error states, dialogs for confirm and park, a budget strip hidden when no limit is set. Radix gives focus trapping and keyboard handling; the port must not lose the announcer or the status states.
9. The dashboard is loopback only and never writes the board, ledger or events.
10. Dependencies are pinned exactly and are releases at least two weeks old, per the owner's earlier rule. Bun is the package manager and runner, never npm or Yarn.

## The theme rule

The oklch tokens in `dashboard/static/dashboard.css` (`:root` and the dark `prefers-color-scheme` block: `--background`, `--foreground`, `--card`, `--muted`, `--muted-foreground`, `--accent`, `--border`, `--input`, `--primary`, `--primary-wash`, `--success`, `--brand`, `--success-wash`, `--destructive`, `--destructive-wash`, `--attention`, `--attention-wash`, `--untested`, `--radius`, `--font`) are copied unchanged into the new app and are its only theme. Their names already match shadcn's. Tailwind's theme maps its colour and radius names onto these variables, so a utility such as `bg-card` resolves to today's value. shadcn's own generated theme is never added. Extra tokens shadcn expects but the dashboard lacks (for example `--popover`, `--secondary`, `--ring`) are defined once, in terms of existing tokens, and the choice is recorded in the token file. The font stack is today's `--font`, with no new font file.

Verification: a Playwright test against the demo seed compares the computed values of every token in light and dark (colour scheme forced) between the old and the new page and fails on any difference.

The New job form keeps every field it has today, including the optional model, sent in the create body exactly as `projects.js` does. Dropping a field would be a feature change, and that is a separate decision.

## Approaches

1. **New `dashboardv1/` app with shadcn on Tailwind v4, full port, then switch (chosen by the owner).** Safe for the old page, nothing usable until the port is done.
2. **Port one screen at a time as React islands in the current page.** Progress shows sooner, but two render systems and Tailwind's reset would share one stylesheet. Rejected.
3. **shadcn-style components with CSS modules and no Tailwind.** Closest CSS to today, but shadcn components are written for Tailwind and each would be rewritten by hand. Rejected.

## How it runs

Development: Vite dev server with hot reload, and the Rust dashboard running separately. The dev proxy is Caddy, as the 2026-10-18 draft decided: `/api/*` goes to the Rust dashboard and everything else to Vite, with the dashboard's two write checks kept in force, not bypassed. Caddy itself denies by default: it accepts only a loopback `Host` on its own port, lets a write (any method but GET and HEAD) through only when `Origin` is exactly `http://<that Host>`, and answers 403 otherwise. Only requests that pass are forwarded, with `Host` and `Origin` rewritten to the Rust dashboard's own loopback address. The Caddyfile and a one-line start script live in `dashboardv1/`.

Static build: `bun run build` writes plain files to `dashboardv1/dist/`. The Rust dashboard embeds them at compile time, so the binary serves only files that were in `dist/` at build time and maps no request path to the file system. A build script reads `dashboardv1/dist/` if it exists and generates a table of path, content type and bytes with `include_bytes!`; with no `dist/` it generates an empty table, so a Rust build without the frontend still compiles and serves the old page only. No new crate is added. Every reply carries the same security headers. The server picks the frontend by a run-time flag, `--ui <classic|v1>`, defaulting to `classic` (the old one) (my call on the flag name). Selecting `v1` on a build with no embedded files stops the server at start with a message that says to run `bun run build` and rebuild. Only one frontend is served per run (my call). With `v1` selected, `/` serves its `index.html`, its hashed `/assets/*` files are served, and the old asset paths (`/app.js` and the others) are not served. The `/api/*` routes and the security headers are identical in both.

## Stack (my calls, builder confirms versions)

| Area | Choice |
|---|---|
| Runner, package manager | Bun |
| Build, dev server | Vite |
| UI | React 19, TypeScript strict |
| Components | shadcn (Radix primitives) copied into `src/ui/`: Dialog, Tabs, Button, Input, Checkbox, Badge, Alert, Sonner or an equivalent toast, Collapsible for the New job panel |
| Styling | Tailwind v4 mapped onto the existing tokens |
| Server state | TanStack Query, polling at today's interval (1 s state, 60 s version), with stale replies dropped as `acceptReply` does today |
| Payload validation | Zod at the API boundary, lenient on unknown and missing fields |
| Unit and component tests | Vitest and Testing Library |
| End to end | Playwright against the Rust dashboard with the demo seed (`tests/seed-demo.sh`) |
| Lint, format | Biome |

## What uses shadcn and what stays custom

shadcn: confirm dialog, park dialog, project tabs, banner, toast, buttons, inputs, checkboxes, badges and chips, the New job panel. Custom: the six-column board, job and spec cards, task list, token and role bars, gate strip, cost panel, agents list, budget strip, status pill and the click-to-copy command list. Custom parts use the same tokens and no shadcn styling.

## Structure (suggested)

```
dashboardv1/
  package.json, bun.lock, tsconfig.json, vite.config.ts, components.json
  Caddyfile
  index.html
  src/
    api/        typed client, error mapping, schemas, mode detection
    features/   board, job-card, spec-card, costs, budget, park-dialog,
                action-dialog, new-job-form, project-tabs, commands, agents
    ui/         shadcn components
    lib/        pure decision functions (actions, review state, stage grouping)
    styles/     tokens.css (copied variables), index.css (Tailwind)
    main.tsx
  tests/        unit, component, e2e
```

## The Rust changes

Small and separate, outside `dashboardv1/`: embed the built folder through a build script and serve it with the same headers, and a `--ui` flag that selects the frontend. Existing Rust tests keep passing. `smoke.sh` and `smoke-home.sh` gain checks for the built assets when the new frontend is selected.

## Testing

- Port the cases in `dashboard/tests/board.test.js`, `projects.test.js`, `order.test.js`, `provider.test.js` and `patch.test.js` to Vitest, so covered behaviour stays covered. `patch.test.js` covers the DOM patcher, which React replaces, so those cases are dropped with a note.
- The old `node --test` runner and `dashboard/tests/*.test.js` stay as they are while the old frontend exists. Removing them belongs to the switch, not to this work.
- Contract tests for the schemas using recorded payloads, including old, partial and unknown-field boards.
- The token-equality script from "The theme rule".
- A check that no built asset contains the token.
- A Playwright run with the CSP header on that fails on any CSP violation in the console.
- A side-by-side screenshot pass per screen, light and dark, old against new, with the demo seed. The owner reviews the differences.

## Done means

All items in the parity checklist work against the demo seed in both modes, all ported tests pass, the token check, token-leak check and CSP run are clean, `bun run build` and the linter pass, the Rust tests pass, and the owner has reviewed the screenshots. Switching the default frontend is a separate decision after that.

## Changes from the 2026-10-18 draft

- Styling: shadcn on Tailwind v4 mapped onto the tokens, replacing "plain CSS split into modules".
- Live push, the stream proxy route and the stream status states are removed from v1. The status pill keeps today's states.
- Everything else (Caddy, Vite, Bun, flag-selected frontend, parity checklist, constraints) carries over.

## Open for the builder

- The exact shape of the generated table and the build script.
- The exact extra tokens for shadcn names the dashboard lacks, within the theme rule.
- Whether Sonner or a smaller toast fits the CSP and the current toast's behaviour.
- Final library versions.

## Risks

- A Radix or shadcn part needs inline styles in markup. The spike in constraint 2 finds this first.
- The Caddy rewrite must match what Rust checks, or writes fail in development only, and Caddy's own check must stay strict, or the proxy becomes a way around the CSRF and DNS rebinding checks. A smoke check covers both.
- Tailwind's preflight reset changes element defaults. It applies only inside the new app, which has its own page, so the old page is unaffected.

## Acceptance criteria

- Every item of the parity list (today's `dashboard/static/` behaviour, including draft cards and retry chips) works against the demo seed in `--root` and `--home` mode.
- The computed value of every theme token matches the old page in light and dark.
- No built asset, page reply, header or log line contains the API token.
- The page runs under the unchanged CSP with no violations in a browser run.
- `bun run typecheck`, `bun run lint`, `bun run test`, `bun run test:e2e` and `bun run build` pass, and so do the dashboard's cargo tests, clippy and the smoke scripts.
- The old frontend and its tests are unchanged and still the default.

## Decisions

- Use React and TypeScript with shadcn components for the dashboard UI, keeping the current theme. Options: stay on plain HTML and JS (rejected), React with plain CSS, React with shadcn. Chosen: React with shadcn. Decided by: user
- Build a new `dashboardv1/` app with shadcn on Tailwind v4, port everything, then switch. Options: that, React islands inside the current page, shadcn-style components with CSS modules and no Tailwind. Chosen: the first. Decided by: user
- "Same design" means the same colours, fonts and layout, with shadcn component shapes allowed to differ slightly. Options: pixel-identical, or the looser rule. Chosen: the looser rule. Decided by: user
- Live push from `factoryd` leaves version 1 and becomes a follow-up issue (#183). Decided by: user, by approving the written design.
- Embed the built frontend in the Rust binary, not serve a run-time folder. Options: embed (the spec's recommended default), serve `--ui-dir` from disk. Chosen: embed, because a run-time folder is served as same-origin script that can reach every write route in home mode and needs path-mapping code that must resist traversal. Decided by: user
