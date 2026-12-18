import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { agentSchema, costsSchema } from "@/api/schemas";
import { CostsPanel } from "@/features/costs/CostsPanel";
import { LogNotice } from "@/features/notice/LogNotice";
import { UnassignedAgents } from "@/features/others/UnassignedAgents";

afterEach(cleanup);

const GROUP = { n: 4, n_approx: 0, median: 120000, low: 90000, high: 150000, roles: {} };

function side(median: number) {
  return { n: 5, n_approx: 0, per_line: { n: 5, median, low: 1, high: 2 } };
}

function costs(extra: Record<string, unknown> = {}) {
  return costsSchema.parse({
    generated_at: 1000,
    groups: { all: GROUP, small: { ...GROUP, n: 1 } },
    roles: { builder: 60, reviewer: 40 },
    ...extra,
  });
}

describe("costs panel", () => {
  it("a_missing_costs_file_shows_an_empty_panel", () => {
    render(<CostsPanel costs={undefined} now={2000} />);
    expect(screen.getByText("Cost per job")).toBeTruthy();
    expect(screen.getByText(/No cost history yet/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "factory costs" })).toBeTruthy();
    expect(screen.queryByRole("table")).toBeNull();
  });

  it("groups_come_in_the_usual_order_with_notes_and_age", () => {
    const { container } = render(<CostsPanel costs={costs()} now={1090} />);
    const rows = [...container.querySelectorAll("tbody th")].map((cell) => cell.textContent);
    expect(rows).toEqual(["small", "all"]);
    expect(screen.getByText("few jobs")).toBeTruthy();
    expect(screen.getByText("updated 1m ago")).toBeTruthy();
  });

  it("role_bars_use_the_style_width", () => {
    const { container } = render(<CostsPanel costs={costs()} now={1000} />);
    const builder = container.querySelector<HTMLElement>("[data-role=builder]");
    expect(builder?.style.width).toBe("60%");
    expect(builder?.className).toContain("role-builder");
    expect(screen.getByText(/^builder 60%/)).toBeTruthy();
  });

  it("the_trend_chart_marks_fell_and_rose", () => {
    const trend = {
      markers: [
        {
          names: ["cache"],
          cut: "abc",
          groups: {
            small: { before: side(100), after: side(50), change_pct: -50, verdict: "fell" },
            medium: { before: side(50), after: side(100), change_pct: 100, verdict: "rose" },
            complex: {
              before: { n: 1, n_approx: 0 },
              after: { n: 0, n_approx: 0 },
              verdict: "not-enough-data",
            },
          },
        },
      ],
      warnings: ["Costs moved a lot"],
    };
    const { container } = render(<CostsPanel costs={costs({ trend })} now={1000} />);
    expect(container.querySelectorAll("td.trend-verdict-fell")).toHaveLength(1);
    expect(container.querySelectorAll("td.trend-verdict-rose")).toHaveLength(1);
    expect(container.querySelectorAll("text.trend-verdict-fell")).toHaveLength(1);
    expect(container.querySelectorAll("text.trend-verdict-rose")).toHaveLength(1);
    expect(container.querySelectorAll("rect.trend-bar")).toHaveLength(4);
    expect(screen.getByText("not enough data (1 before, 0 after)")).toBeTruthy();
    expect(screen.getByText("cache (cut at abc)")).toBeTruthy();
    expect(screen.getByText("Costs moved a lot")).toBeTruthy();
  });
});

describe("log notice", () => {
  it("skipped_lines_show_the_notice", () => {
    render(<LogNotice state={{ skipped_lines: 2 }} />);
    expect(screen.getByText("2 event log lines skipped")).toBeTruthy();
    cleanup();
    render(<LogNotice state={{ skipped_lines: 1 }} />);
    expect(screen.getByText("1 event log line skipped")).toBeTruthy();
  });

  it("nothing_shows_without_skipped_lines", () => {
    const { container } = render(<LogNotice state={{ skipped_lines: 0 }} />);
    expect(container.textContent).toBe("");
  });
});

describe("agents without a job", () => {
  it("agents_without_a_job_are_listed", () => {
    const agent = agentSchema.parse({
      agent_id: "x",
      agent_type: "factory-kb-refresher",
      status: "running",
      last_tool: "Read",
    });
    render(<UnassignedAgents agents={[agent]} now={0} />);
    expect(screen.getByText("Agents without a job")).toBeTruthy();
    expect(screen.getByText("kb-refresher")).toBeTruthy();
  });

  it("no_agents_shows_nothing", () => {
    const { container } = render(<UnassignedAgents agents={[]} now={0} />);
    expect(container.textContent).toBe("");
  });
});
