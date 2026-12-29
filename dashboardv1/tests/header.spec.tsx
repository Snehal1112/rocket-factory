import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import App from "@/App";
import { Header } from "@/features/header/Header";

function reply(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status });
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

describe("header", () => {
  it("the_title_shows_the_logo_mark", () => {
    const { container } = render(<Header status={{ level: "ok", text: "Live" }} version={null} />);
    expect(container.querySelector('img[src="favicon.svg"]')).toBeTruthy();
  });

  it("an_unreachable_api_shows_the_error_state", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("offline")));
    renderApp();
    await waitFor(() => expect(screen.getAllByText(/Server unreachable/)).toHaveLength(2));
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Rocket Factory");
  });

  it("a_disabled_project_shows_its_reason", async () => {
    const fetchMock = vi.fn((path: string) => {
      if (path === "api/projects") {
        return Promise.resolve(
          reply(200, [{ name: "alpha", status: "disabled", reason: "project.toml is broken" }]),
        );
      }
      return Promise.resolve(reply(404, {}));
    });
    vi.stubGlobal("fetch", fetchMock);
    renderApp();
    await waitFor(() =>
      expect(screen.getByText("alpha cannot take work: project.toml is broken")).toBeTruthy(),
    );
    expect(fetchMock.mock.calls.some(([path]) => String(path).endsWith("/state"))).toBe(false);
  });

  it("a_state_error_shows_its_code_and_shows_again_after_a_recovery", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      let down = true;
      vi.stubGlobal(
        "fetch",
        vi.fn((path: string) => {
          if (path === "api/projects") {
            return Promise.resolve(reply(200, [{ name: "alpha", status: "ready" }]));
          }
          if (path !== "api/projects/alpha/state") return Promise.resolve(reply(404, {}));
          return Promise.resolve(
            down
              ? reply(503, { error: { code: "factoryd_unavailable", message: "no daemon" } })
              : reply(200, { jobs: [] }),
          );
        }),
      );
      renderApp();
      await screen.findByText("factoryd_unavailable: no daemon");
      fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
      expect(screen.queryByText("factoryd_unavailable: no daemon")).toBeNull();

      down = false;
      await vi.advanceTimersByTimeAsync(1100);
      await waitFor(() => expect(screen.queryByText("Server unreachable")).toBeNull());

      down = true;
      await vi.advanceTimersByTimeAsync(1100);
      await screen.findByText("factoryd_unavailable: no daemon");
    } finally {
      vi.useRealTimers();
    }
  });

  it("the_version_label_turns_amber_when_versions_differ", () => {
    const { rerender } = render(
      <Header
        status={{ level: "ok", text: "Live" }}
        version={{ dashboard: "0.1.6", factoryd: "0.1.7" }}
      />,
    );
    const label = screen.getByText("v0.1.7");
    expect(label.className).toContain("text-attention");
    rerender(
      <Header
        status={{ level: "ok", text: "Live" }}
        version={{ dashboard: "0.1.6", factoryd: "0.1.6" }}
      />,
    );
    expect(screen.getByText("v0.1.6").className).not.toContain("text-attention");
  });

  it("announces_the_short_text_while_live_and_the_header_text_otherwise", () => {
    const { rerender } = render(
      <Header status={{ level: "ok", text: "Live, updated 1" }} version={null} />,
    );
    expect(screen.getByText("Dashboard is live").getAttribute("aria-live")).toBe("polite");
    rerender(<Header status={{ level: "error", text: "Server unreachable" }} version={null} />);
    expect(screen.getAllByText("Server unreachable")).toHaveLength(2);
  });
});
