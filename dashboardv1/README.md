# dashboardv1

The React frontend for the factory dashboard. The Rust dashboard embeds the built `dist/` and
serves it with `--ui v1`.

```bash
bun install
bun run build       # writes dist/
bun run test:e2e    # builds, embeds, and runs Chromium against the Rust server
```

## Run in development

`bash scripts/dev.sh` starts Vite (port 5173) and the Caddy dev proxy (port 5174, needs `caddy`). Start
the Rust dashboard yourself on port 8765, for example
`cargo run -j4 --manifest-path dashboard/Cargo.toml -- --home ~/.factory --port 8765`, then open
http://127.0.0.1:5174/. Caddy sends `/api/*` to the dashboard and everything else to Vite, so hot
reload works. Set `PROXY_PORT`, `DASH_PORT` or `VITE_PORT` to change a port.

The proxy keeps both write checks of the dashboard in force. It accepts only a loopback `Host` on
its own port, lets a write through only when `Origin` equals `http://<that Host>`, and answers 403
otherwise. Only then does it rewrite `Host` and `Origin` to the dashboard's address.
`dashboard/tests/smoke-v1.sh` checks this with a foreign `Origin`, a foreign `Host` and a
same-origin write.

## Build and embed

`bun run build` writes `dist/`. The dashboard's `build.rs` embeds `dist/` into the binary, so
rebuild the dashboard after the frontend (`cargo build -j4 --manifest-path dashboard/Cargo.toml`).
The binary does not read a folder at run time. A binary built without `dist/` refuses `--ui v1`.

## The `--ui` flag

`factory-server --ui classic` (the default) serves the old page from `dashboard/static/`.
`--ui v1` serves the embedded React page. The API is the same for both. The default stays the old
frontend, and switching it is the owner's call.

## Theme

The theme follows the system: the colour tokens in `src/styles/tokens.css` have a light set and a
dark set under `prefers-color-scheme`, and Tailwind's `dark:` variant is bound to the same media
query (`src/styles/index.css`). There is no toggle and no stored choice, so the page matches the
old one. `tokens.e2e.ts` compares the computed value of every token with the old page in both modes.

## Visual check

`bun run screens` builds, embeds, starts the old and the new page on the same demo seed in home
mode, and writes light and dark screenshots of both (stages board, parked job card, New job panel,
park dialog, action dialog, cost panel, and the board at 390 px wide) to a scratch folder it prints.
The shots never go into git. The last run wrote them to `/tmp/dashboardv1-screens-tTLF6C`. The
owner reviews them side by side; the work is not final until they do.

`bun run test:e2e` also compares every root token of the old page with the new page in light and
dark, searches `dist/` and every reply for a fake API token, and checks the same job cards in the
same columns.

## CSP findings

The dashboard replies with `default-src 'self'` and nothing else, so inline style and script are
blocked. The `policy.e2e.ts` run found three libraries that break it:

- Sonner injects a `<style>` tag when it loads. `src/ui/toaster.tsx` is a small toast of our own.
- Radix Dialog, when modal, uses `react-remove-scroll`, which injects `<style>` tags when it
  opens. `src/ui/dialog.tsx` uses the native `<dialog>` element instead.

- `src/ui/pagination.tsx` is a hand copy of the shadcn Pagination part, because the registry file
  imports an npm package named `cn`. Its arrows are buttons because they lead to no address.

- Zod probes for `new Function` and a strict CSP reports that as a violation even though the throw
  is caught. `src/api/schemas.ts` sets `jitless`.

Radix Tabs and Button run clean. Style set through the DOM (`element.style`) is allowed, so React
`style` props are fine. Check any new shadcn part with `bun run test:e2e`, and do not change the CSP.
