import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { parseState } from "@/api/schemas";
import { Board } from "@/features/board/Board";

afterEach(cleanup);

function job(id: string, stage: string, extra: Record<string, unknown> = {}) {
  return { id, stage, stage_since: Number(id), feature: `Feature ${id}`, ...extra };
}

function renderBoard(raw: Record<string, unknown>, project: string | null = null) {
  const state = parseState({ generated_at: 500, ...raw });
  return render(
    <Board
      state={state}
      project={project}
      onAction={() => {}}
      onPark={() => {}}
      onCost={() => {}}
      onChanges={() => {}}
    />,
  );
}

function columnOf(title: string): HTMLElement {
  const heading = screen.getByRole("heading", { name: new RegExp(`^${title}`) });
  const section = heading.closest("section");
  if (!section) throw new Error(`no column ${title}`);
  return section;
}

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
      onChanges={() => {}}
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

describe("board", () => {
  it("the_board_has_six_columns_in_order", () => {
    renderBoard({});
    const names = Array.from(document.querySelectorAll("h2 [data-title]")).map(
      (title) => title.textContent,
    );
    expect(names).toEqual(["Spec", "Build", "Review", "Approve", "Merged", "Needs human"]);
    expect(screen.getAllByText("Nothing here")).toHaveLength(6);
  });

  it("the_merged_column_shows_the_ten_newest", () => {
    const jobs = Array.from({ length: 12 }, (_, i) =>
      job(String(i + 1).padStart(3, "0"), "merged"),
    );
    renderBoard({ jobs });
    const merged = columnOf("Merged");
    expect(within(merged).getAllByRole("article")).toHaveLength(10);
    expect(within(merged).getByText("12")).toBeTruthy();
    expect(within(merged).getByText("Feature 012")).toBeTruthy();
    expect(within(merged).queryByText("Feature 001")).toBeNull();
  });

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

  it("every_lane_pages_on_its_own", () => {
    const stages = ["spec", "build", "review", "approve", "merged", "needs-human"];
    const jobs = stages.flatMap((stage, lane) =>
      jobsIn(stage, 12).map((j) => ({ ...j, id: String(Number(j.id) + lane * 100) })),
    );
    render(boardOf(jobs));
    fireEvent.click(arrow("Build", "top", "next"));
    expect(pageOf("Build")).toBe("Page 2 of 2");
    expect(within(columnOf("Build")).getAllByRole("article")).toHaveLength(2);
    for (const title of ["Spec", "Review", "Approve", "Merged", "Needs human"]) {
      expect(pageOf(title)).toBe("Page 1 of 2");
      expect(within(columnOf(title)).getAllByRole("article")).toHaveLength(10);
    }
  });

  it("the_stray_lane_pages_too", () => {
    render(boardOf(jobsIn("weird", 12)));
    fireEvent.click(arrow("Unknown stage", "top", "next"));
    expect(within(columnOf("Unknown stage")).getAllByRole("article")).toHaveLength(2);
    expect(pageOf("Unknown stage")).toBe("Page 2 of 2");
    expect(screen.getByText("12 jobs with an unknown stage")).toBeTruthy();
  });

  it("ten_cards_need_no_controls", () => {
    render(boardOf(jobsIn("merged", 10)));
    expect(screen.queryByRole("navigation")).toBeNull();
    expect(screen.queryByText(/^Page /)).toBeNull();
  });

  it("a_lane_that_shrinks_shows_its_last_page", () => {
    const view = render(boardOf(jobsIn("merged", 25)));
    fireEvent.click(arrow("Merged", "top", "next"));
    fireEvent.click(arrow("Merged", "top", "next"));
    view.rerender(boardOf(jobsIn("merged", 12)));
    expect(pageOf("Merged")).toBe("Page 2 of 2");
    expect(within(columnOf("Merged")).getAllByRole("article")).toHaveLength(2);
  });

  it("previous_moves_from_the_page_on_screen_after_a_lane_shrinks", () => {
    const view = render(boardOf(jobsIn("merged", 25)));
    fireEvent.click(arrow("Merged", "top", "next"));
    fireEvent.click(arrow("Merged", "top", "next"));
    view.rerender(boardOf(jobsIn("merged", 12)));
    fireEvent.click(arrow("Merged", "top", "previous"));
    expect(pageOf("Merged")).toBe("Page 1 of 2");
  });

  it("a_lane_that_grows_back_shows_the_chosen_page", () => {
    const view = render(boardOf(jobsIn("merged", 25)));
    fireEvent.click(arrow("Merged", "top", "next"));
    fireEvent.click(arrow("Merged", "top", "next"));
    view.rerender(boardOf([]));
    expect(within(columnOf("Merged")).getByText("Nothing here")).toBeTruthy();
    view.rerender(boardOf(jobsIn("merged", 25)));
    expect(pageOf("Merged")).toBe("Page 3 of 3");
  });

  it("the_heading_counts_every_card", () => {
    render(boardOf(jobsIn("merged", 25)));
    fireEvent.click(arrow("Merged", "top", "next"));
    fireEvent.click(arrow("Merged", "top", "next"));
    expect(screen.getByRole("heading", { name: /^Merged/ }).textContent).toContain("25");
  });

  it("the_focus_stays_on_an_arrow_that_turns_off", () => {
    render(boardOf(jobsIn("merged", 12)));
    const next = arrow("Merged", "top", "next");
    next.focus();
    fireEvent.click(next);
    expect(document.activeElement).toBe(next);
    expect(next.getAttribute("aria-disabled")).toBe("true");
  });

  it("an_unknown_stage_gets_a_stray_column", () => {
    renderBoard({ jobs: [job("001", "weird")] });
    const stray = columnOf("Unknown stage");
    expect(within(stray).getByText("Feature 001")).toBeTruthy();
    expect(screen.getByText("1 job with an unknown stage")).toBeTruthy();
  });

  it("no_stray_column_without_unknown_stages", () => {
    renderBoard({ jobs: [job("001", "build")] });
    expect(screen.queryByRole("heading", { name: /Unknown stage/ })).toBeNull();
  });

  it("cards_have_buttons_only_with_a_project", () => {
    renderBoard({ jobs: [job("001", "build")] });
    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
    cleanup();
    renderBoard({ jobs: [job("001", "build")] }, "demo");
    expect(screen.getByRole("button", { name: "Cancel" })).toBeTruthy();
  });
});

describe("lane scrolling", () => {
  const scroll = vi.fn();
  beforeEach(() => {
    scroll.mockClear();
    Object.defineProperty(Element.prototype, "scrollIntoView", {
      configurable: true,
      value: scroll,
    });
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

  it("a_top_arrow_does_not_scroll", () => {
    render(boardOf(jobsIn("merged", 25)));
    fireEvent.click(arrow("Merged", "top", "next"));
    expect(scroll).not.toHaveBeenCalled();
  });

  it("an_arrow_that_is_off_does_not_scroll", () => {
    render(boardOf(jobsIn("merged", 25)));
    fireEvent.click(arrow("Merged", "bottom", "previous"));
    expect(scroll).not.toHaveBeenCalled();
    expect(pageOf("Merged")).toBe("Page 1 of 3");
  });
});

describe("spec column", () => {
  it("the_spec_column_puts_drafts_first", () => {
    renderBoard({
      jobs: [job("005", "spec")],
      specs: [{ series_id: "s9", title: "Spec nine", stage: "spec", stage_since: 9, plans: [] }],
      drafts: [{ slug: "d1", feature: "Draft one", stage: "interviewing" }],
    });
    const keys = within(columnOf("Spec"))
      .getAllByRole("article")
      .map(
        (card) =>
          card.getAttribute("data-draft") ??
          card.getAttribute("data-spec") ??
          card.getAttribute("data-job"),
      );
    expect(keys).toEqual(["d1", "s9", "005"]);
  });
});
