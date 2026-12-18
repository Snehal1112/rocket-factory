# Dashboard React 1: serve a built folder, scaffold the app, prove the CSP

> **Spec:** docs/superpowers/specs/2026-12-18-dashboard-shadcn-react-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** The Rust dashboard can serve a built `dashboardv1/dist/` folder, and a Bun, Vite, React and shadcn scaffold builds with the existing theme tokens and passes under the dashboard's CSP.

**Commit:** feat(dashboard): serve a built React frontend folder

**Architecture:** A new `static_dir.rs` module in the dashboard maps a request path to a file under a folder given by `--ui-dir`, with the same headers as every other reply. The scaffold lives in `dashboardv1/` next to `dashboard/`. Tailwind v4 maps its colour and radius names onto the copied oklch tokens, and a Playwright run against the real Rust server proves that shadcn parts work with the CSP header on.

**Tech Stack:** Rust (`tiny_http`, no new crates), Bun, Vite, React 19, TypeScript strict, Tailwind v4, shadcn, Biome, Vitest, Playwright.

## Global Constraints

- Rust: run cargo as `cargo test -j4 --manifest-path dashboard/Cargo.toml`; the dashboard is its own workspace. Never `--workspace` or `--all`, never set `CARGO_TARGET_DIR`. No unwrap in production code; tests use `.expect("...")`. Before finishing run `cargo fmt --manifest-path dashboard/Cargo.toml` and `cargo clippy -j4 --manifest-path dashboard/Cargo.toml --all-targets -- -D warnings`.
- Frontend: Bun only (`bun install`, `bun run`), never npm or Yarn. Dependencies are pinned exactly, releases at least two weeks old. Code comments are short full sentences that end with a period. No emojis.
- CSP stays `default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'` (`CSP` in `dashboard/src/server.rs`). No inline script or style in markup, no external fonts, scripts or requests.
- The old frontend in `dashboard/static/` is not changed and stays the default.
- File names must not contain `csp`, `auth`, `secret` or `trust`, because the repo's risk rules match them. Name the CSP e2e file `policy.e2e.ts`.
- `dashboardv1/dist/` and `dashboardv1/node_modules/` are git-ignored.

## Review Focus

1. A request path with `..`, a doubled slash, an encoded `%2e%2e` or a symlink that leaves the folder. The user expects a 404 and no file outside the folder. Pinned by `a_path_outside_the_folder_is_404`.
2. `--ui-dir` pointing at a folder with no `index.html`. The user expects the server to refuse to start with a clear message. Pinned by `a_folder_without_index_html_is_refused`.
3. A POST to a static path. The user expects 405, as today. Pinned by `a_post_to_a_static_file_is_405`.
4. A dev who built nothing. `cargo build` without `dashboardv1/dist/` must still work and serve the old page. Pinned by `no_ui_dir_serves_the_old_page`.
5. Dark mode with no `.dark` class on the page. The theme must follow `prefers-color-scheme`. Pinned by `dark_follows_the_media_query` in the tokens test.

## File Structure

| File | Responsibility |
|---|---|
| `dashboard/src/static_dir.rs` | map a request path to a file in the folder, content types, path safety |
| `dashboard/src/server.rs`, `main.rs` | the `--ui-dir` flag, route selection, headers |
| `dashboardv1/package.json`, `bun.lock`, `tsconfig.json`, `vite.config.ts`, `biome.json`, `components.json`, `index.html` | project setup |
| `dashboardv1/src/styles/tokens.css` | the copied tokens plus the shadcn extras |
| `dashboardv1/src/styles/index.css` | Tailwind import, dark variant, `@theme inline` mapping |
| `dashboardv1/src/ui/` | shadcn components |
| `dashboardv1/tests/tokens.test.ts`, `dashboardv1/tests/e2e/policy.e2e.ts` | token and CSP checks |

---

### Task 1: The server serves a built folder

**Files:**
- Create: `dashboard/src/static_dir.rs`
- Modify: `dashboard/src/server.rs`, `dashboard/src/main.rs`

**Interfaces:**
- Consumes: `Reply`, `text`, `route_request`, the existing header code in `server.rs`.
- Produces: `pub fn serve_file(dir: &Path, request_path: &str) -> Option<Reply>` in `static_dir.rs` (`None` means 404); `Config.ui_dir: Option<PathBuf>`; `pub fn check_ui_dir(dir: &Path) -> Result<(), String>`.

- [ ] **Step 1: Write the failing tests** in `static_dir.rs` (`#[cfg(test)]`, using `tempfile`): `serves_index_html_for_the_root`, `serves_a_hashed_asset_with_its_content_type` (`.js` is `text/javascript; charset=utf-8`, `.css` is `text/css; charset=utf-8`, `.svg`, `.woff2`, `.png`, `.ico`, `.json` and `.map` have fitting types, anything else `application/octet-stream`), `a_path_outside_the_folder_is_404` (cases `/../x`, `//etc/passwd`, `/%2e%2e/x`, and a symlink in the folder that points outside), `a_folder_without_index_html_is_refused`. In `server.rs` tests add `no_ui_dir_serves_the_old_page`, `with_ui_dir_the_old_asset_paths_are_404` (`/app.js`, `/board.js`, `/dashboard.css`, `/dashboard.html`), `with_ui_dir_every_reply_has_the_security_headers`, `a_post_to_a_static_file_is_405`, and `api_routes_are_the_same_with_ui_dir` (`/healthz`, `/api/version`).

- [ ] **Step 2: Run** `cargo test -j4 --manifest-path dashboard/Cargo.toml static_dir` and expect FAIL (module missing).

- [ ] **Step 3: Implement** `serve_file`, `check_ui_dir` and the route. `serve_file` strips the query, percent-decodes once, rejects any component that is not a plain name, canonicalizes the result and requires it to start with the canonical folder. `route_request` tries `serve_file` after the API routes only when `ui_dir` is set, and then the old asset table is skipped. `main.rs` parses `--ui-dir <path>` like the existing flags and calls `check_ui_dir` before binding the port, printing the reason and exiting non-zero on `Err`. The flag works in both `--root` and `--home` mode.

- [ ] **Step 4: Run** `cargo test -j4 --manifest-path dashboard/Cargo.toml` and `bash dashboard/tests/smoke.sh`. Expected: PASS, 0 failed.

### Task 2: The scaffold builds and carries the theme

**Files:**
- Create: `dashboardv1/` files listed in the table above, `dashboardv1/.gitignore`
- Test: `dashboardv1/tests/tokens.test.ts`

**Interfaces:**
- Produces: `bun run dev`, `bun run build` (writes `dist/`), `bun run typecheck`, `bun run lint` (Biome), `bun run test` (Vitest). `tokens.css` holds the 20 colour tokens plus `--radius` and `--font` byte-identical to the `:root` and the `prefers-color-scheme: dark` block of `dashboard/static/dashboard.css`, then an "extras" block for the names shadcn expects (`--card-foreground`, `--popover`, `--popover-foreground`, `--primary-foreground`, `--secondary`, `--secondary-foreground`, `--accent-foreground`, `--destructive-foreground`, `--ring`), each defined only in terms of existing tokens, in both schemes.

- [ ] **Step 1: Write the failing test** `tokens.test.ts` with `copied_tokens_match_the_old_css` (parse both files, compare every variable name and value in the light block and in the dark media block), `extras_only_reference_existing_tokens`, and `dark_follows_the_media_query` (`index.css` contains `@custom-variant dark (@media (prefers-color-scheme: dark))` and no `.dark` rule).

- [ ] **Step 2: Run** `cd dashboardv1 && bun run test` and expect FAIL.

- [ ] **Step 3: Scaffold.** `bun create vite` with the React TypeScript template, then add Tailwind v4 with its Vite plugin, Biome, Vitest with Testing Library and jsdom, and `class-variance-authority`, `clsx`, `tailwind-merge`, `lucide-react`. `index.css` imports Tailwind, then `tokens.css`, sets the custom dark variant to the media query, and maps `--color-*` and `--radius-*` onto the tokens with `@theme inline` (including the dashboard's own `success`, `brand`, `attention`, `untested` and the `-wash` tokens as `--color-<name>`). `components.json` sets `cssVariables` to true and the CSS file to `src/styles/index.css`. The base layer sets `body` to the dashboard's `font: 13px/1.5 var(--font)`, ligatures off, tabular numbers and `letter-spacing: -0.011em`. Never run the shadcn CLI's theme options; `shadcn add` for components only. Vite `build.outDir` is `dist`, with no source-map inline and no `eval`. Keep the generated `src/App.tsx` as a one-line placeholder.

- [ ] **Step 4: Run** `bun run typecheck && bun run lint && bun run test && bun run build`. Expected: all exit 0, and `dist/index.html` exists.

### Task 3: The CSP spike

**Files:**
- Create: `dashboardv1/src/ui/dialog.tsx`, `tabs.tsx`, `sonner.tsx` (via `bunx shadcn@latest add dialog tabs sonner`), `dashboardv1/playwright.config.ts`, `dashboardv1/tests/e2e/policy.e2e.ts`
- Modify: `dashboardv1/src/App.tsx` (a throwaway spike page), `dashboardv1/package.json` (`test:e2e` script)

**Interfaces:**
- Produces: `bun run test:e2e`, which builds, starts the Rust dashboard with `--root <demo root> --ui-dir dashboardv1/dist` (the demo root comes from `dashboard/tests/seed-demo.sh`), runs Playwright in Chromium and stops the server. The helper `startDashboard(): Promise<{ url: string; stop(): Promise<void> }>` in `dashboardv1/tests/e2e/server.ts` is reused by every later e2e test.

- [ ] **Step 1: Write the failing test** `policy.e2e.ts`: `dialog_tabs_and_toast_run_under_the_csp` opens the spike page, clicks a button that opens the Dialog, switches a Tab, fires a toast, and collects `console` messages and `securitypolicyviolation` events; it asserts the dialog is visible, the second tab panel is visible, the toast text is visible and the violation list is empty. Also `the_reply_carries_the_csp_header` (the `Content-Security-Policy` header equals the dashboard's string exactly).

- [ ] **Step 2: Run** `bun run test:e2e` and expect FAIL.

- [ ] **Step 3: Implement** the spike page and the config. Run once with `bunx playwright install chromium`. If a component only works with an inline style or script in markup, replace it with a smaller one and write the reason in `dashboardv1/README.md` under "CSP findings"; do not change the CSP. Leave the spike page in place; the shell plan replaces it.

- [ ] **Step 4: Run** `bun run test:e2e`. Expected: PASS, no violations.

Next plan: docs/superpowers/plans/2026-12-18-dashboard-shadcn-react/plan-02-api-and-logic.md
