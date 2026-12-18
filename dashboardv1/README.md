# dashboardv1

The React frontend for the factory dashboard. The Rust dashboard embeds the built `dist/` and
serves it with `--ui v1`.

```bash
bun install
bun run build       # writes dist/
bun run test:e2e    # builds, embeds, and runs Chromium against the Rust server
```

## CSP findings

The dashboard replies with `default-src 'self'` and nothing else, so inline style and script are
blocked. The `policy.e2e.ts` run found two libraries that break it:

- Sonner injects a `<style>` tag when it loads. `src/ui/toaster.tsx` is a small toast of our own.
- Radix Dialog, when modal, uses `react-remove-scroll`, which injects `<style>` tags when it
  opens. `src/ui/dialog.tsx` uses the native `<dialog>` element instead.

Radix Tabs and Button run clean. Style set through the DOM (`element.style`) is allowed, so React
`style` props are fine. Check any new shadcn part with `bun run test:e2e`, and do not change the CSP.
