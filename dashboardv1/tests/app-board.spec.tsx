import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import App from "@/App";

function reply(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status });
}

function job(id: string, extra: Record<string, unknown>) {
  return { id, feature: `Feature ${id}`, stage_since: Number(id), head: "abc123", ...extra };
}

const JOBS = [
  job("7", {
    stage: "needs-human",
    has_park: true,
    park_resume: "build",
    park_kind: "other",
    reason: "stuck",
    reviews: { code: "pass" },
  }),
  job("8", { stage: "approve", reviews: { code: "pass" } }),
  job("9", {
    stage: "needs-human",
    reason: "changes",
    reviews: { code: "changes" },
    last_review: { round: 1, verdict: "changes", blockers: 1 },
  }),
  job("10", {
    stage: "needs-human",
    reason: "checks",
    park_kind: "checks-failed",
    reviews: { code: "pass" },
  }),
];

const PARK = { kind: "other", reason: "stuck for good", at: 1, next: [], parts: [] };

type Posted = { path: string; body: string | undefined };

// A home server with one project, or a single root when `home` is false. Writes are recorded and
// answered with `write`.
function stubApi(home: boolean, write: () => Response = () => reply(200, {})) {
  const posted: Posted[] = [];
  const fetchMock = vi.fn((path: string, init?: RequestInit) => {
    if (init?.method === "POST") {
      posted.push({ path, body: init.body as string | undefined });
      return Promise.resolve(write());
    }
    if (path === "api/projects") {
      return Promise.resolve(
        home ? reply(200, [{ name: "alpha", status: "ready" }]) : reply(404, {}),
      );
    }
    if (path === "api/projects/alpha/state" || path === "api/state") {
      return Promise.resolve(reply(200, { generated_at: 500, jobs: JOBS }));
    }
    if (path === "api/projects/alpha/jobs/7/park") return Promise.resolve(reply(200, PARK));
    return Promise.resolve(reply(404, {}));
  });
  vi.stubGlobal("fetch", fetchMock);
  return posted;
}

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <App />
    </QueryClientProvider>,
  );
}

async function card(id: string): Promise<HTMLElement> {
  // The summary line also names the jobs, so the card is found by its own attribute.
  return waitFor(() => {
    const found = document.querySelector<HTMLElement>(`[data-job="${id}"]`);
    if (!found) throw new Error(`no card ${id}`);
    return found;
  });
}

// jsdom has no showModal, so the stub opens the dialog the way the browser would.
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = function showModal() {
    this.setAttribute("open", "");
  };
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  sessionStorage.clear();
});

describe("app board wiring", () => {
  it("see_what_went_wrong_opens_the_park_dialog_and_try_again_retries", async () => {
    const posted = stubApi(true);
    renderApp();
    fireEvent.click(within(await card("7")).getByRole("button", { name: "See what went wrong" }));
    await screen.findByText("stuck for good");
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(posted).toHaveLength(1));
    expect(posted[0].path).toBe("api/projects/alpha/jobs/7/retry");
  });

  it.each([
    ["7", "Rework", "Rework job 7"],
    ["7", "Cancel", "Cancel job 7"],
    ["9", "Approve", "Approve job 9 with open blockers"],
    ["10", "Approve anyway", "Approve job 10 with failed checks"],
  ])("card_%s_%s_opens_the_action_dialog", async (id, label, title) => {
    const posted = stubApi(true);
    renderApp();
    fireEvent.click(within(await card(id)).getByRole("button", { name: label }));
    await screen.findByRole("heading", { name: title });
    expect(posted).toHaveLength(0);
  });

  it("a_plain_approve_posts_with_the_head", async () => {
    const posted = stubApi(true);
    renderApp();
    fireEvent.click(within(await card("8")).getByRole("button", { name: "Approve" }));
    await waitFor(() => expect(posted).toHaveLength(1));
    expect(posted[0].path).toBe("api/projects/alpha/jobs/8/approve");
    expect(JSON.parse(posted[0].body ?? "{}")).toEqual({ head: "abc123" });
  });

  it("a_failed_approve_shows_its_code_in_the_banner", async () => {
    stubApi(true, () =>
      reply(409, { error: { code: "review_missing", message: "The review has not run." } }),
    );
    renderApp();
    fireEvent.click(within(await card("8")).getByRole("button", { name: "Approve" }));
    await screen.findByText("review_missing: The review has not run.");
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(screen.queryByText("review_missing: The review has not run.")).toBeNull();
  });

  it("switching_projects_goes_back_to_page_one", async () => {
    const merged = (prefix: string) =>
      Array.from({ length: 15 }, (_, i) => ({
        ...job(String(i + 1).padStart(3, "0"), { stage: "merged" }),
        feature: `${prefix} ${i + 1}`,
      }));
    vi.stubGlobal(
      "fetch",
      vi.fn((path: string) => {
        if (path === "api/projects") {
          const names = ["alpha", "beta"];
          return Promise.resolve(
            reply(
              200,
              names.map((name) => ({ name, status: "ready" })),
            ),
          );
        }
        const name = /^api\/projects\/(\w+)\/state$/.exec(path)?.[1];
        return Promise.resolve(
          name ? reply(200, { generated_at: 500, jobs: merged(name) }) : reply(404, {}),
        );
      }),
    );
    renderApp();
    const open = async (name: string) => {
      const tab = await screen.findByRole("tab", { name });
      fireEvent.mouseDown(tab, { button: 0 });
      await screen.findByText(`${name} 15`);
    };
    // Both boards are loaded once, so the last switch shows a cached board at once.
    await open("beta");
    await open("alpha");
    const top = screen.getByRole("navigation", { name: "Merged pages, top" });
    fireEvent.click(within(top).getByRole("button", { name: "Go to next page" }));
    expect(screen.getByText("alpha 1")).toBeTruthy();
    await open("beta");
    expect(screen.getAllByText("Page 1 of 2")).toHaveLength(2);
    expect(screen.queryByText("beta 1")).toBeNull();
  });

  it("root_mode_shows_no_buttons", async () => {
    stubApi(false);
    renderApp();
    const parked = await card("7");
    expect(within(parked).queryByRole("button", { name: "Rework" })).toBeNull();
    expect(within(parked).queryByRole("button", { name: "Cancel" })).toBeNull();
    expect(within(await card("8")).queryByRole("button", { name: "Approve" })).toBeNull();
    // The park button is a read, so root mode keeps it.
    expect(within(parked).getByRole("button", { name: "See what went wrong" })).toBeTruthy();
  });
});
