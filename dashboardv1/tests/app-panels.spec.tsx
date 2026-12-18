import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import App from "@/App";

function reply(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status });
}

const AGENT = { agent_id: "x", agent_type: "factory-kb-refresher", status: "running" };

// A home server with one project whose state is `state`, or a disabled project.
function stubApi(project: Record<string, unknown>, state: Record<string, unknown>) {
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string) => {
      if (path === "api/projects") return Promise.resolve(reply(200, [project]));
      if (path === "api/projects/alpha/state") return Promise.resolve(reply(200, state));
      return Promise.resolve(reply(404, {}));
    }),
  );
}

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <App />
    </QueryClientProvider>,
  );
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  sessionStorage.clear();
});

describe("the panels under the board", () => {
  it("the_page_shows_the_notice_the_agents_and_an_empty_cost_panel", async () => {
    stubApi(
      { name: "alpha", status: "ready" },
      { generated_at: 500, jobs: [], skipped_lines: 3, unassigned_agents: [AGENT], costs: null },
    );
    renderApp();
    await screen.findByText("3 event log lines skipped");
    expect(screen.getByText("Agents without a job")).toBeTruthy();
    expect(screen.getByText(/No cost history yet/)).toBeTruthy();
  });

  it("a_board_error_shows_in_the_header_status_only", async () => {
    stubApi(
      { name: "alpha", status: "ready" },
      { generated_at: 500, jobs: [], board_error: "board unreadable" },
    );
    renderApp();
    await waitFor(() => expect(screen.getAllByText("board unreadable").length).toBeGreaterThan(0));
    const header = screen.getByRole("heading", { level: 1 }).closest("header");
    for (const node of screen.getAllByText("board unreadable")) {
      expect(header?.contains(node)).toBe(true);
    }
  });

  it("a_disabled_project_shows_none_of_the_panels", async () => {
    stubApi(
      { name: "alpha", status: "disabled", reason: "project.toml is broken" },
      { generated_at: 500, jobs: [], skipped_lines: 3, unassigned_agents: [AGENT], costs: null },
    );
    renderApp();
    await screen.findByText("alpha cannot take work: project.toml is broken");
    expect(screen.queryByText(/event log lines? skipped/)).toBeNull();
    expect(screen.queryByText("Agents without a job")).toBeNull();
    expect(screen.queryByText(/No cost history yet/)).toBeNull();
  });
});
