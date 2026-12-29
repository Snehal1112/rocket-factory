# Paging in every board lane

> **Spec:** docs/superpowers/specs/2026-12-29-lane-pagination-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** Every lane of the React dashboard shows ten cards at a time, with previous and next arrows and "Page 3 of 17" above and below the cards.

**Commit:** feat(dashboardv1): page through every board lane

**Architecture:** The page already receives every card. A pure function in `src/lib/board.ts` cuts one page out of a lane, and each lane component holds its own page number. The arrows are a small copy of the shadcn Pagination part, wrapped by one control that a lane draws twice.

**Tech Stack:** React 19, TypeScript, Tailwind v4, shadcn, lucide-react, Vitest, Playwright, Bun.

## Global Constraints

- Run frontend scripts as `bun run --cwd dashboardv1 <script>`, without extra arguments. Never npm or Yarn. In a fresh worktree run `bun install --cwd dashboardv1 --frozen-lockfile` once first.
- No new package. `dashboardv1/package.json` and `dashboardv1/bun.lock` do not change. Do not run `shadcn add`: the current registry file imports an npm package named `cn`, and this project has `cn` in `@/lib/utils`.
- The content security policy does not change. No `<style>` element.
- Colours come only from the current tokens. `src/styles/` does not change.
- `dashboard/static/`, `dashboard/src/` and `crates/` do not change.
- A page holds 10 cards in every lane, drafts included.
- The labels are exactly `Go to previous page`, `Go to next page` and `<lane> pages, top` or `<lane> pages, bottom`. The text is exactly `Page X of Y`.
- Comments are short full sentences that end with a period. No emojis.

## Review Focus

1. A lane shrinks while its last page is open, and the user clicks previous. The user expects the page before the one on screen, not a click that seems to do nothing. Pinned by `previous_moves_from_the_page_on_screen_after_a_lane_shrinks`.
2. One refresh returns an empty board, and the next one is full again. The user expects the same page as before. Pinned by `a_lane_that_grows_back_shows_the_chosen_page`.
3. The Spec lane has more than ten drafts. The user expects the rest on page 2, before any card. Pinned by `drafts_can_fill_more_than_one_page`.
4. A keyboard user reaches the last page. The user expects the focus to stay on the arrow. Pinned by `the_focus_stays_on_an_arrow_that_turns_off`.
5. The user clicks an arrow that is off at the bottom of a lane. The user expects nothing to move or scroll. Pinned by `an_arrow_that_is_off_does_not_scroll`.

## File Structure

| File | Responsibility |
|---|---|
| `dashboardv1/src/lib/board.ts` | `PAGE_SIZE`, `lanePage`, grouping without a limit |
| `dashboardv1/src/ui/pagination.tsx` (new) | the shadcn Pagination part, with buttons |
| `dashboardv1/src/features/board/LanePager.tsx` (new) | the arrows and the page text of one lane |
| `dashboardv1/src/features/board/Column.tsx` | the page number of a lane, its cards, the two controls |
| `dashboardv1/src/features/board/Board.tsx`, `dashboardv1/src/App.tsx` | the merged limit goes away |
| `dashboardv1/tests/board.spec.ts`, `tests/board/lane-pager.spec.tsx` (new), `tests/board/board.spec.tsx`, `tests/app-board.spec.tsx`, `tests/e2e/pager.e2e.ts` (new) | tests |
| `dashboard/README.md`, `dashboardv1/README.md` | docs |

---

### Task 1: The page of a lane and its controls

**Files:**
- Modify: `dashboardv1/src/lib/board.ts`
- Create: `dashboardv1/src/ui/pagination.tsx`, `dashboardv1/src/features/board/LanePager.tsx`
- Modify: `dashboardv1/README.md`
- Test: `dashboardv1/tests/board.spec.ts`, `dashboardv1/tests/board/lane-pager.spec.tsx`

**Interfaces:**
- Consumes: `Column`, `Card` from `@/lib/board`, `DraftCard` from `@/api/types`, `Button` from `@/ui/button`, `cn` from `@/lib/utils`.
- Produces in `src/lib/board.ts`: `export const PAGE_SIZE = 10;`, `export type LanePage = { page: number; pages: number; drafts: DraftCard[]; cards: Card[] };` and `export function lanePage(column: Column, page: number): LanePage`.
- Produces in `src/ui/pagination.tsx`: `Pagination` (`React.ComponentProps<"nav">`), `PaginationContent` (`React.ComponentProps<"ul">`), `PaginationItem` (`React.ComponentProps<"li">`), `PaginationPrevious` and `PaginationNext` (both `React.ComponentProps<typeof Button>`).
- Produces in `src/features/board/LanePager.tsx`: `export function LanePager({ lane, place, page, pages, onPage }: Props)` with `lane: string`, `place: "top" | "bottom"`, `page: number`, `pages: number`, `onPage: (page: number) => void`.
- `MERGED_LIMIT` and the fourth parameter of `groupByStage` stay in this task, because the board still uses them.

- [ ] **Step 1: Read** the spec sections Design 1 to 3, `dashboardv1/src/lib/board.ts`, `dashboardv1/src/ui/button.tsx`, `dashboardv1/tests/board.spec.ts` and the CSP findings in `dashboardv1/README.md`.
- [ ] **Step 2: Write the failing tests for `lanePage`** in a new `describe("lanePage")` in `tests/board.spec.ts`. Reuse `makeJob`, `makeDraft` and `column` of that file, and import the type `Card`. Build lanes through `groupByStage` with `build` jobs, which have no limit today.

```ts
function buildLane(count: number) {
  const jobs = Array.from({ length: count }, (_, n) =>
    makeJob({ id: String(n + 1).padStart(3, "0"), stage_since: n + 1 }),
  );
  return column(groupByStage(jobs, [], []), "build");
}

const jobIds = (cards: Card[]) =>
  cards.map((c) => (c.kind === "job" ? c.job.id : c.spec.series_id));

it("a_page_holds_ten_cards", () => {
  const lane = buildLane(25);
  const pages = [1, 2, 3].map((page) => lanePage(lane, page));
  expect(PAGE_SIZE).toBe(10);
  expect(pages.map((p) => p.cards.length)).toEqual([10, 10, 5]);
  expect(pages.map((p) => [p.page, p.pages])).toEqual([[1, 3], [2, 3], [3, 3]]);
  expect(jobIds(pages[0].cards)[0]).toBe("025");
  expect(jobIds(pages[1].cards)[0]).toBe("015");
  expect(jobIds(pages[2].cards)).toEqual(["005", "004", "003", "002", "001"]);
});

it("drafts_come_first_and_count_for_the_page", () => {
  const jobs = Array.from({ length: 12 }, (_, n) =>
    makeJob({ id: String(n + 1).padStart(3, "0"), stage: "spec", stage_since: n + 1 }),
  );
  const drafts = [makeDraft({ slug: "a" }), makeDraft({ slug: "b" })];
  const lane = column(groupByStage(jobs, [], drafts), "spec");
  const first = lanePage(lane, 1);
  expect(first.drafts.map((d) => d.slug)).toEqual(["a", "b"]);
  expect(first.cards).toHaveLength(8);
  const second = lanePage(lane, 2);
  expect(second.drafts).toEqual([]);
  expect(jobIds(second.cards)).toEqual(["004", "003", "002", "001"]);
});
```

  More tests in the same shape:

| Name | Input | Assertions |
|---|---|---|
| `ten_cards_are_one_page_and_eleven_are_two` | `buildLane(10)`, `buildLane(11)` | `pages` is 1 with 10 cards. `pages` is 2 and page 2 has only `001` |
| `an_empty_lane_has_one_page` | `buildLane(0)`, page 1 | equals `{ page: 1, pages: 1, drafts: [], cards: [] }` |
| `drafts_can_fill_more_than_one_page` | 11 drafts with slugs `d1` to `d11` and one `spec` job `001` | page 1 has 10 drafts and no card. Page 2 has the draft `d11` and the card `001` |
| `a_page_out_of_range_is_moved_into_range` | `buildLane(25)` with pages 0, -1 and 9 | `page` is 1, 1 and 3, and page 9 has the same cards as page 3 |

- [ ] **Step 3: Write the failing tests for the controls** in `tests/board/lane-pager.spec.tsx`, with `afterEach(cleanup)` as in `tests/board/board.spec.tsx`.

```tsx
function renderPager(props: Partial<ComponentProps<typeof LanePager>> = {}) {
  const onPage = vi.fn();
  render(<LanePager lane="Merged" place="top" page={2} pages={3} onPage={onPage} {...props} />);
  return onPage;
}
const previous = () => screen.getByRole("button", { name: "Go to previous page" });
const next = () => screen.getByRole("button", { name: "Go to next page" });

it("the_arrows_ask_for_the_page_before_and_after", () => {
  const onPage = renderPager();
  expect(screen.getByText("Page 2 of 3")).toBeTruthy();
  fireEvent.click(previous());
  fireEvent.click(next());
  expect(onPage.mock.calls).toEqual([[1], [3]]);
});

it("an_arrow_at_the_end_is_off_and_does_nothing", () => {
  const first = renderPager({ page: 1 });
  expect(previous().getAttribute("aria-disabled")).toBe("true");
  expect(previous().hasAttribute("disabled")).toBe(false);
  expect(next().getAttribute("aria-disabled")).not.toBe("true");
  fireEvent.click(previous());
  expect(first).not.toHaveBeenCalled();
  cleanup();
  const last = renderPager({ page: 3 });
  expect(next().getAttribute("aria-disabled")).toBe("true");
  expect(previous().getAttribute("aria-disabled")).not.toBe("true");
  fireEvent.click(next());
  expect(last).not.toHaveBeenCalled();
});
```

| Name | Input | Assertions |
|---|---|---|
| `one_page_draws_no_controls` | `page={1} pages={1}` | `screen.queryByRole("navigation")` is null and `screen.queryByText(/^Page /)` is null |
| `the_controls_name_the_lane_and_the_place` | `place` top, then bottom | `getByRole("navigation", { name: "Merged pages, top" })`, then `"Merged pages, bottom"` |
| `only_the_top_text_is_announced` | `place` top, then bottom | `getByText("Page 2 of 3").getAttribute("aria-live")` is `"polite"`, then null |

- [ ] **Step 4: Run** `bun run --cwd dashboardv1 test`. Expected: FAIL. `lane-pager.spec.tsx` cannot resolve `@/features/board/LanePager`, and the new `lanePage` tests fail with `lanePage is not a function`. Every older test passes.
- [ ] **Step 5: Implement `PAGE_SIZE`, `LanePage` and `lanePage`** in `src/lib/board.ts`. Treat drafts and cards as one list with the drafts first: slice the drafts by the page's start and end, and the cards by the same bounds minus the number of drafts, never below 0. `pages` is `Math.max(1, Math.ceil(total / PAGE_SIZE))`, and `page` is moved into 1 to `pages`.
- [ ] **Step 6: Create `src/ui/pagination.tsx`** in the style of `src/ui/button.tsx`. The class names and `data-slot` values are fixed:

| Part | `data-slot` | Classes and attributes |
|---|---|---|
| `Pagination` | `pagination` | `mx-auto flex w-full justify-center`, `aria-label="pagination"` before the spread props, so a caller can replace it |
| `PaginationContent` | `pagination-content` | `flex flex-row items-center gap-1` |
| `PaginationItem` | `pagination-item` | none |
| `PaginationPrevious` | from `Button` | `Button` with `type="button"`, `variant="ghost"`, `size="icon-xs"`, `aria-label="Go to previous page"`, child `ChevronLeftIcon` |
| `PaginationNext` | from `Button` | the same with `aria-label="Go to next page"` and `ChevronRightIcon` |

  Both buttons also get the classes `aria-disabled:cursor-default aria-disabled:opacity-50 aria-disabled:hover:bg-transparent`. A comment at the top of the file says that this is the shadcn part with buttons instead of links and with the local `cn`.
- [ ] **Step 7: Create `src/features/board/LanePager.tsx`.** It returns null when `pages` is 1 or less. Otherwise it draws `Pagination` with the label, a `PaginationContent` with `w-full justify-between`, and three items: previous, the text in `text-muted-foreground text-xs`, next. An arrow at the end gets `aria-disabled={true}` and its click does not call `onPage`. The top control has `mb-2`, the bottom one `mt-3`.
- [ ] **Step 8: Run** `bun run --cwd dashboardv1 test`, then `typecheck` and `lint` the same way. Expected: PASS, with 11 more tests than before.
- [ ] **Step 9: Update `dashboardv1/README.md`.** Add a bullet to the list in CSP findings or a short paragraph after it: `src/ui/pagination.tsx` is a hand copy of the shadcn part, because the registry file imports an npm package named `cn`, and its arrows are buttons because they lead to no address.

### Task 2: Paging in the lanes

**Files:**
- Modify: `dashboardv1/src/features/board/Column.tsx`, `dashboardv1/src/features/board/Board.tsx`, `dashboardv1/src/lib/board.ts`, `dashboardv1/src/App.tsx`, `dashboard/README.md`
- Create: `dashboardv1/tests/e2e/pager.e2e.ts`
- Test: `dashboardv1/tests/board/board.spec.tsx`, `dashboardv1/tests/board.spec.ts`, `dashboardv1/tests/app-board.spec.tsx`

**Interfaces:**
- Consumes: `lanePage(column: Column, page: number): LanePage` with `{ page, pages, drafts, cards }` from `@/lib/board`, and `LanePager` from `./LanePager` with the props `lane`, `place` (`"top" | "bottom"`), `page`, `pages`, `onPage(page)`. `LanePager` draws nothing for one page.
- Produces: `groupByStage(jobs: Job[], specs: SpecCard[], drafts: DraftCard[]): Column[]`, which returns every card of every lane. The `Column` component without the `onMore` prop. `MERGED_LIMIT` no longer exists.

- [ ] **Step 1: Read** the spec sections Design 4 and Error handling, `Column.tsx`, `Board.tsx`, `ParkDialog.tsx:83` for the optional `scrollIntoView`, `tests/board/board.spec.tsx`, the test `switching_projects_goes_back_to_ten_merged_cards` in `tests/app-board.spec.tsx`, and `tests/e2e/policy.e2e.ts` with `tests/e2e/server.ts`.
- [ ] **Step 2: Write the failing lane tests** in `tests/board/board.spec.tsx`. Keep `the_merged_column_shows_the_ten_newest`. Remove `show_more_adds_ten_older_merged_cards_at_a_time`, `ten_merged_cards_need_no_show_more_button` and `the_opened_merged_cards_stay_after_a_refresh`. Add these helpers and tests:

```tsx
type Place = "top" | "bottom";

function jobsIn(stage: string, count: number) {
  return Array.from({ length: count }, (_, i) => job(String(i + 1).padStart(3, "0"), stage));
}

function boardOf(jobs: unknown[]) {
  return (
    <Board
      state={parseState({ generated_at: 500, jobs })}
      project={null}
      onAction={() => {}}
      onPark={() => {}}
      onCost={() => {}}
    />
  );
}

function arrow(lane: string, place: Place, way: "previous" | "next") {
  const pager = screen.getByRole("navigation", { name: `${lane} pages, ${place}` });
  return within(pager).getByRole("button", { name: `Go to ${way} page` });
}

// The page text of the top control. The bottom one must say the same.
function pageOf(lane: string): string {
  const texts = within(columnOf(lane)).getAllByText(/^Page \d+ of \d+$/);
  expect(texts).toHaveLength(2);
  expect(texts[1].textContent).toBe(texts[0].textContent);
  return texts[0].textContent ?? "";
}

it("both_controls_move_the_lane", () => {
  render(boardOf(jobsIn("merged", 25)));
  expect(pageOf("Merged")).toBe("Page 1 of 3");
  fireEvent.click(arrow("Merged", "top", "next"));
  expect(pageOf("Merged")).toBe("Page 2 of 3");
  const merged = within(columnOf("Merged"));
  expect(merged.getAllByRole("article")).toHaveLength(10);
  expect(merged.getByText("Feature 015")).toBeTruthy();
  expect(merged.queryByText("Feature 016")).toBeNull();
  fireEvent.click(arrow("Merged", "bottom", "next"));
  expect(pageOf("Merged")).toBe("Page 3 of 3");
  expect(merged.getAllByRole("article")).toHaveLength(5);
  fireEvent.click(arrow("Merged", "bottom", "previous"));
  expect(pageOf("Merged")).toBe("Page 2 of 3");
});

it("the_page_stays_after_a_refresh", () => {
  const view = render(boardOf(jobsIn("merged", 25)));
  fireEvent.click(arrow("Merged", "top", "next"));
  view.rerender(boardOf(jobsIn("merged", 26)));
  expect(pageOf("Merged")).toBe("Page 2 of 3");
  const merged = within(columnOf("Merged"));
  expect(merged.getByText("Feature 016")).toBeTruthy();
  expect(merged.queryByText("Feature 006")).toBeNull();
});
```

| Name | Steps | Assertions |
|---|---|---|
| `every_lane_pages_on_its_own` | 12 jobs in each of `spec`, `build`, `review`, `approve`, `merged`, `needs-human`, with ids that differ between lanes (add 100 per lane). Click next in Build | Build says `Page 2 of 2` and has 2 articles. The other five say `Page 1 of 2` and have 10 |
| `the_stray_lane_pages_too` | 12 jobs in stage `weird`, click next in `Unknown stage` | 2 articles, `Page 2 of 2`, and the text `12 jobs with an unknown stage` |
| `ten_cards_need_no_controls` | 10 merged jobs | no `navigation` role on the page, and no text that matches `/^Page /` |
| `a_lane_that_shrinks_shows_its_last_page` | 25 merged jobs, next twice, rerender with 12 | `Page 2 of 2` and 2 articles |
| `previous_moves_from_the_page_on_screen_after_a_lane_shrinks` | the same, then click previous once | `Page 1 of 2` |
| `a_lane_that_grows_back_shows_the_chosen_page` | 25 merged jobs, next twice, rerender with no jobs, rerender with 25 | `Nothing here` in Merged after the first rerender, then `Page 3 of 3` |
| `the_heading_counts_every_card` | 25 merged jobs, next twice | the lane heading contains `25` |
| `the_focus_stays_on_an_arrow_that_turns_off` | 12 merged jobs, `focus()` the top next arrow, click it | `document.activeElement` is that arrow, and its `aria-disabled` is `"true"` |

  The scroll tests stub the method that jsdom lacks and take it away again in `afterEach`:

```tsx
describe("lane scrolling", () => {
  const scroll = vi.fn();
  beforeEach(() => {
    scroll.mockClear();
    Object.defineProperty(Element.prototype, "scrollIntoView", { configurable: true, value: scroll });
  });
  afterEach(() => {
    Reflect.deleteProperty(Element.prototype, "scrollIntoView");
  });

  it("a_bottom_arrow_brings_the_heading_into_view", () => {
    render(boardOf(jobsIn("merged", 25)));
    fireEvent.click(arrow("Merged", "bottom", "next"));
    expect(scroll.mock.calls).toEqual([[{ block: "nearest", inline: "nearest" }]]);
    expect(scroll.mock.contexts[0]).toBe(screen.getByRole("heading", { name: /^Merged/ }));
  });
});
```

| Name | Steps | Assertions |
|---|---|---|
| `a_top_arrow_does_not_scroll` | 25 merged jobs, click the top next arrow | `scroll` is not called |
| `an_arrow_that_is_off_does_not_scroll` | 25 merged jobs, click the bottom previous arrow on page 1 | `scroll` is not called, `Page 1 of 3` |

- [ ] **Step 3: Change the other unit tests.** In `tests/board.spec.ts` replace the tests `the merged column keeps the 10 newest cards of any kind and counts all` and `columns other than merged are not capped` with this one, and drop the `MERGED_LIMIT` import:

```ts
it("every_lane_keeps_all_its_cards", () => {
  const jobs = ["merged", "build"].flatMap((stage, lane) =>
    Array.from({ length: 12 }, (_, n) =>
      makeJob({ id: String(lane * 100 + n + 1), stage, stage_since: n + 1 }),
    ),
  );
  const columns = groupByStage(jobs, [], []);
  for (const key of ["merged", "build"]) {
    expect(column(columns, key).cards).toHaveLength(12);
    expect(column(columns, key).count).toBe(12);
  }
});
```

  In `tests/app-board.spec.tsx` rename the project switch test to `switching_projects_goes_back_to_page_one`. Keep its setup and its `open` helper. After `open("alpha")` it clicks `Go to next page` inside the navigation `Merged pages, top` and expects `alpha 1` on the page. After `open("beta")` it expects two texts `Page 1 of 2` and no `beta 1`.
- [ ] **Step 4: Run** `bun run --cwd dashboardv1 test`. Expected: FAIL. The new lane tests find no `navigation` role, and `every_lane_keeps_all_its_cards` gets 10 merged cards instead of 12.
- [ ] **Step 5: Change `src/lib/board.ts`:** remove `MERGED_LIMIT`, the fourth parameter of `groupByStage` and the slice. The comment on `Column.count` says that it counts every card, on all pages.
- [ ] **Step 6: Change `Column.tsx`:** `const [page, setPage] = useState(1)`, a ref on the `h2`, and `lanePage(column, page)` for the drafts and cards it draws. The top `LanePager` sits between the heading and the cards, the bottom one after the cards, both with `lane={column.title}`. Both set the page they are asked for. The bottom one then calls `scrollIntoView?.({ block: "nearest", inline: "nearest" })` on the heading. The `h2` gets the class `scroll-mt-4`. Remove `onMore`, the button, the "of" text and the imports they leave unused. "Nothing here" still depends on `column.count === 0`.
- [ ] **Step 7: Change `Board.tsx` and `App.tsx`:** remove the `mergedLimit` state and the `onMore` prop. Keep the `key` on `Board` in `App.tsx`, and change its comment to say that a new project starts at page 1 of every lane.
- [ ] **Step 8: Run** `bun run --cwd dashboardv1 test`, then `typecheck` and `lint` the same way. Expected: PASS. Then search `dashboardv1/src` and `dashboardv1/tests` for `MERGED_LIMIT`, `mergedLimit` and `onMore`. Expected: no match.
- [ ] **Step 9: Write the browser test** `tests/e2e/pager.e2e.ts`. Start `startDashboard({ frontend: "v1" })` as `policy.e2e.ts` does, and collect page errors and policy violations the same way. The demo seed has one merged job, so 24 more make 25 and three pages.

```ts
test("a_bottom_arrow_shows_the_top_of_the_next_page", async ({ page }) => {
  await page.route("**/api/state", async (route) => {
    const response = await route.fetch();
    const state = await response.json();
    const more = Array.from({ length: 24 }, (_, i) => ({
      id: String(101 + i),
      stage: "merged",
      feature: `Old job ${101 + i}`,
      stage_since: 1000 + i,
    }));
    await route.fulfill({ response, json: { ...state, jobs: [...state.jobs, ...more] } });
  });
  await page.goto(dashboard.url);
  const heading = page.getByRole("heading", { name: /^Merged/ });
  const bottom = page.getByRole("navigation", { name: "Merged pages, bottom" });
  await expect(bottom.getByText("Page 1 of 3")).toBeVisible();
  await bottom.scrollIntoViewIfNeeded();
  await expect(heading).not.toBeInViewport();
  await bottom.getByRole("button", { name: "Go to next page" }).click();
  await expect(bottom.getByText("Page 2 of 3")).toBeAttached();
  await expect(heading).toBeInViewport();
  expect(problems).toEqual([]);
});
```

  `problems` is the list of page errors and policy violations. If the heading is still in the viewport before the click, make the window lower with `page.setViewportSize({ width: 1280, height: 500 })`, and do not remove that assertion.
- [ ] **Step 10: Run** `bun run --cwd dashboardv1 test:e2e`. It builds the page and the server itself. Expected: PASS, the policy, parity, token, leak and cost tests included.
- [ ] **Step 11: Update `dashboard/README.md`,** the `/api/state` row. Replace the words about the "Show 10 more" button: the classic page shows the 10 newest cards in Merged, and the React page shows 10 cards per page in each lane, with arrows above and below the cards.

Next plan: none
