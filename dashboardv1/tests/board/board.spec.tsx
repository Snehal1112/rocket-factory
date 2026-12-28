import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { parseState } from "@/api/schemas";
import { Board } from "@/features/board/Board";
import { Summary } from "@/features/board/Summary";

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
    />,
  );
}

function columnOf(title: string): HTMLElement {
  const heading = screen.getByRole("heading", { name: new RegExp(`^${title}`) });
  const section = heading.closest("section");
  if (!section) throw new Error(`no column ${title}`);
  return section;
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

  it("show_more_adds_ten_older_merged_cards_at_a_time", () => {
    const jobs = Array.from({ length: 25 }, (_, i) =>
      job(String(i + 1).padStart(3, "0"), "merged"),
    );
    renderBoard({ jobs });
    const merged = within(columnOf("Merged"));
    expect(merged.getByText("10 of 25")).toBeTruthy();

    fireEvent.click(merged.getByRole("button", { name: "Show 10 more" }));
    expect(merged.getAllByRole("article")).toHaveLength(20);
    expect(merged.getByText("20 of 25")).toBeTruthy();
    expect(merged.getByText("Feature 006")).toBeTruthy();
    expect(merged.queryByText("Feature 005")).toBeNull();

    fireEvent.click(merged.getByRole("button", { name: "Show 5 more" }));
    expect(merged.getAllByRole("article")).toHaveLength(25);
    expect(merged.queryByRole("button", { name: /^Show \d+ more$/ })).toBeNull();
    expect(merged.queryByText(/ of 25$/)).toBeNull();
  });

  it("ten_merged_cards_need_no_show_more_button", () => {
    const jobs = Array.from({ length: 10 }, (_, i) =>
      job(String(i + 1).padStart(3, "0"), "merged"),
    );
    renderBoard({ jobs });
    expect(screen.queryByRole("button", { name: /^Show \d+ more$/ })).toBeNull();
  });

  it("the_opened_merged_cards_stay_after_a_refresh", () => {
    const jobs = Array.from({ length: 25 }, (_, i) =>
      job(String(i + 1).padStart(3, "0"), "merged"),
    );
    const board = (all: unknown[]) => (
      <Board
        state={parseState({ generated_at: 500, jobs: all })}
        project={null}
        onAction={() => {}}
        onPark={() => {}}
        onCost={() => {}}
      />
    );
    const view = render(board(jobs));
    fireEvent.click(screen.getByRole("button", { name: "Show 10 more" }));
    view.rerender(board([...jobs, job("026", "merged")]));
    const merged = within(columnOf("Merged"));
    expect(merged.getAllByRole("article")).toHaveLength(20);
    expect(merged.getByText("20 of 26")).toBeTruthy();
    expect(merged.getByText("Feature 026")).toBeTruthy();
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

describe("summary", () => {
  it("the_summary_counts_each_stage", () => {
    const state = parseState({
      jobs: [
        job("001", "build", { agents: [{ agent_id: "a", status: "running" }] }),
        job("002", "review"),
        job("003", "spec"),
        job("004", "merged"),
        job("005", "needs-human", { park_resume: "build", reason: "stuck" }),
      ],
    });
    render(<Summary state={state} />);
    expect(screen.getByText("1 job needs you")).toBeTruthy();
    expect(screen.getByText(/2 more jobs are still running\. 1 plan is waiting\./)).toBeTruthy();
    expect(screen.getByText("stuck")).toBeTruthy();
    expect(screen.getByRole("button", { name: "factory retry 005" })).toBeTruthy();
  });

  it("running_jobs_name_the_working_agents", () => {
    const state = parseState({
      jobs: [job("001", "build", { agents: [{ agent_id: "a", status: "running" }] })],
    });
    render(<Summary state={state} />);
    expect(screen.getByText("1 job is in progress")).toBeTruthy();
    expect(screen.getByText(/1 agent is working\. Nothing needs you right now\./)).toBeTruthy();
  });

  it("an_empty_board_says_no_jobs_yet", () => {
    render(<Summary state={parseState({})} />);
    expect(screen.getByText("No jobs yet")).toBeTruthy();
  });

  it("only_waiting_plans_and_merged_jobs_read_correctly", () => {
    render(<Summary state={parseState({ jobs: [job("001", "spec")] })} />);
    expect(screen.getByText("1 plan is waiting")).toBeTruthy();
    cleanup();
    render(<Summary state={parseState({ jobs: [job("001", "merged")] })} />);
    expect(screen.getByText("All caught up")).toBeTruthy();
    expect(screen.getByText(/1 job merged\./)).toBeTruthy();
  });

  it("drafts_are_counted_with_the_stale_ones", () => {
    const drafts = [
      { slug: "a", stage: "interviewing", stale: true },
      { slug: "b", stage: "interviewing" },
    ];
    render(<Summary state={parseState({ drafts })} />);
    expect(screen.getByText(/2 drafts are in the Spec column \(1 stale\)\./)).toBeTruthy();
  });

  it("at_most_three_needs_human_jobs_are_listed", () => {
    const jobs = ["001", "002", "003", "004"].map((id) => job(id, "needs-human"));
    render(<Summary state={parseState({ jobs })} />);
    expect(screen.getByText("4 jobs need you")).toBeTruthy();
    expect(screen.getAllByRole("listitem")).toHaveLength(3);
  });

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
