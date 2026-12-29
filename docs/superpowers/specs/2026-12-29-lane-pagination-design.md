# Page through the cards of every lane

## Goal

Every lane of the React dashboard shows its cards ten at a time, with previous and next arrows and a "Page 3 of 17" text, so old jobs and their costs can be reached without one very long lane.

## Overview

Finished jobs pile up in the Merged lane. On 2026-12-29 this project had 135 merged jobs and 30 merged specs, which is 165 cards. The lane has a "Show 10 more" button, so reaching the oldest card takes 16 clicks and leaves all 165 cards in one lane. The other lanes have no limit at all and grow with every waiting job.

The owner asked for pagination in each lane, built with the shadcn Pagination component.

## Current state

| Part | Today | Where |
|---|---|---|
| Grouping | `groupByStage(jobs, specs, drafts, mergedLimit)` returns one `Column` per stage, newest first, drafts first in Spec, plus a stray column for an unknown stage | `dashboardv1/src/lib/board.ts:62` |
| Limit | `MERGED_LIMIT = 10` cuts only the Merged lane | `dashboardv1/src/lib/board.ts:15`, `:91` |
| Count | `Column.count` is every card of the lane, also the hidden ones | `dashboardv1/src/lib/board.ts:29` |
| Opened cards | `Board` holds `mergedLimit` in state and passes `onMore` to each lane | `dashboardv1/src/features/board/Board.tsx:20`, `:37` |
| Button | `Column` draws "Show N more" and "10 of 165" below the cards | `dashboardv1/src/features/board/Column.tsx:53` |
| Project switch | `App` gives `Board` the project as its `key`, so its state starts again | `dashboardv1/src/App.tsx:91` |
| shadcn parts | Copied into `src/ui/`, with `cn` from `@/lib/utils`. There is no pagination part | `dashboardv1/components.json`, `dashboardv1/src/ui/button.tsx` |

Gaps:

- Merged can only grow on the page. There is no way back to a short lane except a reload.
- No other lane has a limit.
- The classic page (`dashboard/static/board.js:962`) shows the 10 newest merged cards. It stays as it is.

## Non-goals

- No change to the classic page in `dashboard/static/`.
- No change to the Rust dashboard, its API or the board file. The page already receives every card.
- No page size picker, no page number in the web address, no jump to a page number.

## Design

```
StateView -> groupByStage -> Column (every card of the lane)
                               |
                     Column.tsx holds `page`
                               |
                     lanePage(column, page) -> { page, pages, drafts, cards }
                               |
          LanePager (top)  ->  cards of the page  ->  LanePager (bottom)
```

A lane with more than one page looks like this:

```
 Merged  Landed on main      165
 ‹       Page 3 of 17          ›
 [ ten cards ]
 ‹       Page 3 of 17          ›
```

### 1. The page of a lane: `src/lib/board.ts`

- `export const PAGE_SIZE = 10;` replaces `MERGED_LIMIT`.
- `groupByStage(jobs, specs, drafts)` loses its fourth parameter and returns every card of every lane. Order and `count` do not change.
- A new pure function cuts one page:

```ts
export type LanePage = {
  // The page shown, from 1 to `pages`.
  page: number;
  pages: number;
  drafts: DraftCard[];
  cards: Card[];
};

export function lanePage(column: Column, page: number): LanePage;
```

- Drafts and cards are one list for paging, drafts first. A page holds at most `PAGE_SIZE` of them together.
- `pages` is `Math.max(1, Math.ceil(total / PAGE_SIZE))`, where `total` is `column.drafts.length + column.cards.length`.
- A `page` below 1 gives page 1, and a `page` above `pages` gives the last page.

Example: Spec has 2 drafts and 12 cards. Page 1 is both drafts and the first 8 cards. Page 2 is no draft and the last 4 cards.

### 2. The shadcn part: `src/ui/pagination.tsx`

A copy of the shadcn `new-york` Pagination part, with these changes:

- `cn` comes from `@/lib/utils`. The current registry file imports it from an npm package named `cn`. Do not run `shadcn add` for this part and do not add that package.
- It exports `Pagination` (`nav`), `PaginationContent` (`ul`), `PaginationItem` (`li`), `PaginationPrevious` and `PaginationNext`. The numbered link and the ellipsis are left out, because nothing uses them.
- `PaginationPrevious` and `PaginationNext` are our `Button` with `type="button"`, `variant="ghost"` and `size="icon-xs"`, not `<a>` elements, because they lead to no address. They show only the chevron icon. The labels stay `Go to previous page` and `Go to next page`.
- `data-slot` names stay as in shadcn: `pagination`, `pagination-content`, `pagination-item`.

### 3. The controls: `src/features/board/LanePager.tsx`

```ts
type Props = {
  // The lane title, for the label of the controls.
  lane: string;
  place: "top" | "bottom";
  page: number;
  pages: number;
  onPage: (page: number) => void;
};
export function LanePager(props: Props) /* an element or null */
```

- With `pages` of 1 it draws nothing.
- The `nav` has the label `<lane> pages, <place>`, for example `Merged pages, top`, so the two controls of a lane and the lanes themselves can be told apart.
- The text is `Page 3 of 17`, between the two arrows. The arrows sit at the left and right edge.
- On page 1 the previous arrow is off, and on the last page the next arrow is off. An arrow that is off has `aria-disabled="true"`, looks faded and does nothing on a click. It does not use the `disabled` attribute, because that would drop the keyboard focus when the last page is reached.
- The text of the top control has `aria-live="polite"`, so a screen reader hears a page change once. The bottom one has no live region.

### 4. The lane: `src/features/board/Column.tsx` and `Board.tsx`

- `Column` holds `const [page, setPage] = useState(1)` and draws `lanePage(column, page)`. The `onMore` prop, the "Show N more" button and the "10 of 165" text go away.
- A click asks for the shown page plus or minus one, not the stored one. So after a lane shrinks, the arrows move from the page the user sees.
- The number in the lane heading stays the count of every card.
- The top control sits between the heading and the cards, the bottom one below the cards.
- A click on a bottom arrow also brings the lane heading into view with `scrollIntoView?.({ block: "nearest", inline: "nearest" })` on the `h2`. When the heading is already on screen, nothing moves. The heading gets `scroll-mt-4` so it does not stick to the window edge. A click on a top arrow never scrolls. The call is optional because jsdom has no `scrollIntoView`, as in `ParkDialog.tsx:83`.
- `Board` loses `mergedLimit`. Every lane, the stray one included, pages on its own.
- `App.tsx` keeps the `key` on `Board`. Its comment says that a new project starts at page 1 of every lane.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| Lane with 0 cards | "Nothing here", no controls |
| Lane with exactly 10 cards | All 10, no controls |
| Lane with 11 cards | Two pages, 10 and 1 |
| A card arrives while page 3 is open | Page 3 stays open and its cards move down by one. The total can grow |
| The open page no longer exists | The last page is shown |
| The lane grows back after that | The page chosen before is shown again. This also keeps the place when one refresh returns an empty board |
| More than 10 drafts | Drafts fill page 1 and go on to page 2, before any card |
| Unknown stage | The stray lane pages like the others. The "N jobs with an unknown stage" line counts all of them |
| Needs human with more than 10 jobs | Paged newest first like every lane. The banner and the heading still count all of them |
| Project switch or browser reload | Every lane is at page 1 |
| A card's details are opened by hand and its page is left | The card is back in its default state when the page is opened again |
| A dialog is open for a job on another page | It stays open, because the dialogs read the full job list |

## Testing

`dashboardv1/tests/board.spec.ts` (`lanePage`, `groupByStage`):

- `every_lane_keeps_all_its_cards`: 12 merged jobs and 12 build jobs give 12 cards each. It replaces the two tests about the merged cap.
- `a_page_holds_ten_cards`: 25 cards give 3 pages of 10, 10 and 5.
- `ten_cards_are_one_page_and_eleven_are_two`.
- `an_empty_lane_has_one_page`.
- `drafts_come_first_and_count_for_the_page`: 2 drafts and 12 cards.
- `drafts_can_fill_more_than_one_page`: 11 drafts and 1 card.
- `a_page_out_of_range_is_moved_into_range`: 0, -1 and 9 of 3 pages.

`dashboardv1/tests/board/lane-pager.spec.tsx` (`LanePager`):

- `one_page_draws_no_controls`.
- `the_controls_name_the_lane_and_the_place`.
- `the_arrows_ask_for_the_page_before_and_after`.
- `an_arrow_at_the_end_is_off_and_does_nothing`: first and last page, `aria-disabled` and no call.
- `only_the_top_text_is_announced`.

`dashboardv1/tests/board/board.spec.tsx` (the lanes):

- `every_lane_pages_on_its_own`: 12 cards in each of the six lanes, page 2 in one leaves the others at page 1.
- `the_stray_lane_pages_too`.
- `both_controls_move_the_lane`.
- `the_page_stays_after_a_refresh`: page 2 of 25, then a newer card arrives.
- `a_lane_that_shrinks_shows_its_last_page`: also that previous then goes one page back from the shown page, and that a lane that grows back shows the chosen page.
- `a_bottom_arrow_brings_the_heading_into_view` and `a_top_arrow_does_not_scroll`, with a stubbed `scrollIntoView`.
- `the_heading_counts_every_card`.

`dashboardv1/tests/app-board.spec.tsx`: `switching_projects_goes_back_to_page_one` replaces the test about ten merged cards.

`dashboardv1/tests/e2e/pager.e2e.ts`: `a_bottom_arrow_shows_the_top_of_the_next_page` adds 25 merged jobs to the real state reply with `page.route`, scrolls to the bottom arrow, clicks it, and expects "Page 2 of 3", the Merged heading in the viewport and no content security policy violation.

Commands, from the repo root:

```bash
bun run --cwd dashboardv1 typecheck
bun run --cwd dashboardv1 lint
bun run --cwd dashboardv1 test
bun run --cwd dashboardv1 build
bun run --cwd dashboardv1 test:e2e
```

## Files changed

| File | Change |
|---|---|
| `dashboardv1/src/lib/board.ts` | `PAGE_SIZE`, `lanePage`, no merged limit |
| `dashboardv1/src/ui/pagination.tsx` | new, the shadcn part |
| `dashboardv1/src/features/board/LanePager.tsx` | new, the controls |
| `dashboardv1/src/features/board/Column.tsx` | page state, two controls, no "Show more" |
| `dashboardv1/src/features/board/Board.tsx` | no merged limit |
| `dashboardv1/src/App.tsx` | the comment on the `key` |
| `dashboardv1/tests/` | the tests above |
| `dashboard/README.md` | the `/api/state` row: the React page shows 10 cards per page in each lane, the classic page the 10 newest merged cards |
| `dashboardv1/README.md` | a line that `src/ui/pagination.tsx` is copied by hand, and why |

## Constraints

- No new package. `lucide-react` and the `Button` part are already there.
- The content security policy does not change (`dashboardv1/README.md`, CSP findings).
- Colours and fonts come from the current tokens.
- The controls fit a lane of 17rem, the smallest lane width in `Board.tsx`.
- Bun only, never npm or Yarn.

## Acceptance criteria

- Each lane, the stray lane included, shows at most 10 cards at a time, drafts included.
- A lane with more than 10 cards has previous and next arrows and "Page X of Y" both above and below its cards.
- A lane with 10 cards or fewer has no controls.
- Paging one lane does not change another lane.
- The open page number stays the same after a refresh, and the last page is shown when the open page no longer exists.
- A bottom arrow brings the lane heading into view, and a top arrow does not scroll.
- The previous arrow is off on page 1 and the next arrow is off on the last page, and both keep the keyboard focus.
- The lane heading and the banner still count every card.
- A project switch shows page 1 of every lane.
- The "Show 10 more" button and `MERGED_LIMIT` are gone from `dashboardv1/`.
- `dashboardv1/package.json` and `dashboardv1/bun.lock` do not change.
- Typecheck, lint, unit tests, build and the e2e tests pass.

## Out of scope

- Search or filters for old jobs.
- Paging in the classic page.

## Decisions

- How do older cards in a lane become reachable? Options: real pages, "Show 10 more" in every lane, leave Merged as it is. Chosen: real pages in each lane, built with the shadcn Pagination component. Decided by: user
- What do the controls look like? Options: A page numbers with arrows, B arrows with "Page 8 of 17", C arrows with a card range. Chosen: B. Decided by: user
- What happens to an open page when the board refreshes and a card arrives? Options: A stay on the page number, B follow the cards, C jump to page 1. Chosen: A. Decided by: user
- How many cards does a page hold? Options: 10 in every lane, a size per lane, a size picker. Chosen: 10 in every lane, as Merged has today. Decided by: call
- When do the controls show? Options: always, only when a lane has more than one page. Chosen: only with more than one page. Decided by: call
- What does a project switch do? Options: back to page 1, remember the page per project. Chosen: back to page 1, as the board does today. Decided by: call
- How does Needs human behave with more than 10 cards? Options: A same paging as every lane, B never page it, C page it oldest first. Chosen: A. Decided by: user
- Where do the arrows sit? Options: A top of the lane, B bottom of the lane, C both. Chosen: C. Decided by: user
- Where is the page number kept? Options: 1 in the open page only, 2 in the web address. Chosen: 1. Decided by: user
- Where is a page cut? Options: in the page from the full list, on the server. Chosen: in the page, because the banner, the totals and the dialogs need every job. Decided by: call
- What are the arrows? Options: links as in shadcn, buttons. Chosen: buttons, because they lead to no address. Decided by: call
- What does a bottom arrow do besides paging? Options: nothing, bring the lane heading into view. Chosen: bring the heading into view. Decided by: call
