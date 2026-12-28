import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { JobCostDialog } from "@/features/job-cost/JobCostDialog";

// role, round, model, [input, cache_write, cache_read, output] in tokens, the same in micro-dollars.
const RUNS = [
  ["builder", 1, "claude-sonnet-5-5", [52, 77989, 1621813, 21760], [104, 194973, 162181, 217600]],
  ["builder", 1, "claude-sonnet-5-5", [76, 57521, 4275573, 20977], [152, 143803, 427557, 209770]],
  ["builder", 1, "claude-sonnet-5-5", [34, 53531, 793646, 13809], [68, 133828, 79365, 138090]],
  ["reviewer", 1, "claude-opus-5-5", [20, 63900, 439086, 6636], [80, 319500, 87817, 132720]],
  ["security-review", 1, "claude-opus-5-5", [8, 49906, 106262, 4480], [32, 249530, 21252, 89600]],
  ["builder", 2, "claude-sonnet-5-5", [22, 20139, 733313, 5855], [44, 50348, 73331, 58550]],
  ["reviewer", 2, "claude-sonnet-5-5", [4, 23165, 14161, 1022], [8, 57913, 1416, 10220]],
  ["security-review", 2, "claude-sonnet-5-5", [4, 22855, 13851, 825], [8, 57138, 1385, 8250]],
] as const;

type Quad = readonly [number, number, number, number];

const split = ([input, cache_write, cache_read, output]: Quad) => ({
  input,
  cache_write,
  cache_read,
  output,
});

const JOB_144 = {
  runs: RUNS.map(([role, round, model, tokens, micro]) => ({
    role,
    round,
    provider: "claude",
    model,
    tokens: split(tokens),
    micro_usd: split(micro),
    approximate: false,
  })),
  total_micro_usd: 2926633,
  unpriced: 0,
  approximate: 0,
  skipped: 0,
};

const NO_RUNS = { ...JOB_144, runs: [], total_micro_usd: 0 };

// A smaller job, so the second job of a test has figures of its own.
const ONE_RUN = {
  ...JOB_144,
  runs: JOB_144.runs.slice(0, 1),
  total_micro_usd: 574858,
};

function reply(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status });
}

// Mode detection asks for the project list first, so the stub answers it.
function stubApi(cost: (path: string) => Response) {
  const fetchMock = vi.fn((path: string) =>
    Promise.resolve(path === "api/projects" ? reply(200, []) : cost(path)),
  );
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

// The key follows the job id, as in the page, so another job starts on a fresh dialog.
function dialog(jobId: string, live = false) {
  return (
    <QueryClientProvider client={client}>
      <JobCostDialog key={jobId} project="alpha" jobId={jobId} live={live} onClose={() => {}} />
    </QueryClientProvider>
  );
}

let client = new QueryClient();

// jsdom has no showModal, so the stub opens the dialog the way the browser would.
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = function showModal() {
    this.setAttribute("open", "");
  };
});

// jsdom has no ResizeObserver, which the chart needs.
beforeEach(() => {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
});

afterEach(() => {
  cleanup();
  client = new QueryClient();
  vi.unstubAllGlobals();
});

describe("JobCostDialog", () => {
  it("the_dialog_says_it_is_loading_until_the_reply_comes", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn((path: string) =>
        path === "api/projects" ? Promise.resolve(reply(200, [])) : new Promise<Response>(() => {}),
      ),
    );
    render(dialog("144"));
    await screen.findByText("Loading the cost...");
    expect(screen.queryByRole("tab")).toBeNull();
  });

  it("a_role_with_odd_characters_still_gets_its_colour", async () => {
    const odd = { ...JOB_144, runs: JOB_144.runs.map((run) => ({ ...run, role: "my role (x)" })) };
    stubApi(() => reply(200, odd));
    const { container } = render(dialog("144"));
    await screen.findByText("$2.93 estimated");
    fireEvent.mouseDown(screen.getByRole("tab", { name: "By role" }), { button: 0 });
    await screen.findByText("my role (x): $2.93 (100%)");
    const chart = container.querySelector<HTMLElement>("[data-slot=chart]");
    expect(chart?.style.getPropertyValue("--color-bar-0")).not.toBe("");
  });

  it("the_dialog_opens_on_the_runs", async () => {
    stubApi(() => reply(200, JOB_144));
    render(dialog("144"));
    await screen.findByText("$2.93 estimated");
    expect(screen.getByRole("heading", { name: "Job 144 cost" })).toBeTruthy();
    expect(screen.getByRole("tab", { name: "By run" }).getAttribute("aria-selected")).toBe("true");
    expect(screen.getByRole("figure", { name: "Cost by run" })).toBeTruthy();
    const items = screen.getAllByRole("listitem");
    expect(items).toHaveLength(8);
    expect(items[0]?.textContent).toBe("1 R1 builder: $0.57");
  });

  it("the_tabs_switch_the_view", async () => {
    stubApi(() => reply(200, JOB_144));
    render(dialog("144"));
    await screen.findByText("$2.93 estimated");
    fireEvent.mouseDown(screen.getByRole("tab", { name: "By role" }), { button: 0 });
    await screen.findByText("builder: $1.89 (65%)");
    fireEvent.mouseDown(screen.getByRole("tab", { name: "By token type" }), { button: 0 });
    await screen.findByText("Cache write: $1.21 (41%)");
  });

  it("it_never_renders_a_table_or_a_style_element", async () => {
    stubApi(() => reply(200, JOB_144));
    render(dialog("144"));
    await screen.findByText("$2.93 estimated");
    const box = screen.getByRole("dialog", { hidden: true });
    expect(box.querySelector("table")).toBeNull();
    expect(box.querySelector("style")).toBeNull();
  });

  it("a_job_without_runs_says_so", async () => {
    stubApi(() => reply(200, NO_RUNS));
    render(dialog("144"));
    await screen.findByText("No agent runs recorded for this job yet.");
    expect(screen.queryByRole("tab")).toBeNull();
    expect(screen.queryByText(/estimated/)).toBeNull();
  });

  it("a_failed_load_can_be_tried_again", async () => {
    let calls = 0;
    stubApi(() => {
      calls += 1;
      return calls === 1 ? reply(500, { error: "boom" }) : reply(200, JOB_144);
    });
    render(dialog("144"));
    fireEvent.click(await screen.findByRole("button", { name: "Try again" }));
    await screen.findByText("$2.93 estimated");
  });

  it("a_running_agent_is_noted", async () => {
    stubApi(() => reply(200, JOB_144));
    render(dialog("144", true));
    await screen.findByText("The agent that is running is not counted yet.");
  });

  it("opening_another_job_shows_its_own_cost", async () => {
    stubApi((path) => reply(200, path.includes("/145/") ? ONE_RUN : JOB_144));
    const { rerender } = render(dialog("144"));
    await screen.findByText("$2.93 estimated");
    fireEvent.mouseDown(screen.getByRole("tab", { name: "By role" }), { button: 0 });
    await screen.findByText("builder: $1.89 (65%)");
    rerender(dialog("145"));
    await screen.findByText("$0.57 estimated");
    await waitFor(() =>
      expect(screen.getByRole("tab", { name: "By run" }).getAttribute("aria-selected")).toBe(
        "true",
      ),
    );
  });
});
