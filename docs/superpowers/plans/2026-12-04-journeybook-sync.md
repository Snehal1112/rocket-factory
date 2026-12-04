# Journeybook sync plan

**Goal:** Bring `journeybook/` up to date with the factory as it is at v0.6.0.

**Spec:** `journeybook/.claude/authoring-steps.md` (its rules are binding).

## Global Constraints

- All paths are inside the worktree `/home/numericlabs/data/rocket/rocket-factory/.worktrees/journeybook-sync`. Never edit the main checkout.
- `docs/guides/factory-user-guide.md` is the source for every journeybook claim. Transcribe, never invent.
- Existing step ids are permanent. Never rename or reuse one. A step whose subject no longer exists is removed, and its id stays unused.
- Every `why`, `verify` and `after` needs a `source`.
- Each task ends green, run from `journeybook/`: `bun run typecheck`, `bun run lint`, `bun run check:links`, `bun run build`.
- Use Bun only. Never commit `dist/` or `node_modules/`.
- Commit with the `dev-workflow-skills:1-git-commit` skill. No push.
- Never run a `factory` or `factoryd` command that changes state. `--help` is fine.

## What changed

Run `git diff 932b82a..HEAD -- docs/guides/factory-user-guide.md` to see the guide changes since the journeybook was last transcribed.

### Task 1: Check the user guide against the code

**Files:** `docs/guides/factory-user-guide.md` only.

- [ ] Compare the guide with `docs/reference/software-factory.md`, `docs/reference/project-toml-reference.md`, `docs/reference/projects-and-supervisor.md`, the CLI definitions in `crates/factory-cli/src/` and `factory --help` / `factoryd --help` built from this worktree (`cargo build -j4 -p factory-cli -p factory-supervisor`).
- [ ] Cover at least the features merged since 2026-10-30 that a user can see: commands and flags, park reasons, project settings, presets, intake, setup commands, default-deny builder rules, format and lint gates, security review, signed commits, cleanup on merge, ticket filing, cancel and series changes, dashboard buttons.
- [ ] Fix only what is wrong or missing in the guide. Keep its style and section numbers. Do not renumber existing sections.
- [ ] The code wins over any doc. Report each change with the `file:line` that proves it.

### Task 2: Setup, first feature and bigger features (journeys A, B, C)

**Files:** `journeybook/src/data/journeys-a-c.ts`.

- [ ] Fix every step that disagrees with the current guide (sections 3 to 5, 6.1, 6.2, 6.15, 6.17).
- [ ] Add steps for what is new there, for example the `**Commit:**` plan header line, the Python preset, the builder command list of `project show`, setup commands and series replacement.

### Task 3: Stopped jobs and looking back (journeys D, E)

**Files:** `journeybook/src/data/journeys-d-e.ts`.

- [ ] Fix every step that disagrees with guide sections 6.3 to 6.13 and 9.
- [ ] Add steps for `factory retry`, `factory sync`, the new park reasons, new approve and rework refusals, `cancel --force` on a running driver, automatic cleanup, ticket filing and issue intake. Intake may be its own journey only if it does not fit E; a new journey needs the same registration in `src/data/index.ts`.

### Task 4: Background runs, upkeep and dashboard (journeys F, G, H)

**Files:** `journeybook/src/data/journeys-f-h.ts`.

- [ ] Fix every step that disagrees with guide sections 6.14 to 6.20, 7 and 8.
- [ ] Add steps for `factoryd enqueue --retry`, its refusals, preset refresh after an upgrade, `builder_allow` and the dashboard Retry button.

### Task 5: Reference panels, source date and README

**Files:** `journeybook/src/data/reference.ts`, `journeybook/src/data/index.ts`, `journeybook/README.md`, and a component only if it hardcodes a stale fact or count.

- [ ] Update setup script, glossary, pipeline, message table, program matrix, command groups, flag traps and corrections against guide sections 2, 9, 11, 13 and 14. For example the park actions that should now say `retry`, and the `factoryd enqueue --approve --series` refusal text.
- [ ] Search `journeybook/src/components/` and `index.html` for stale facts (committer role, preset lists, journey or step counts).
- [ ] Set `source.asOf` to `2026-12-04` in `index.ts`. Fix the journey count in the README.
