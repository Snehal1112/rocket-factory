import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useMode, useState } from "@/api/hooks";

function reply(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status });
}

function wrapper() {
  const client = new QueryClient({
    defaultOptions: { queries: { gcTime: Number.POSITIVE_INFINITY } },
  });
  return ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
}

afterEach(() => vi.unstubAllGlobals());

describe("useMode", () => {
  it("asks again after a failed detection until it succeeds", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const fetchMock = vi
        .fn()
        .mockRejectedValueOnce(new TypeError("offline"))
        .mockResolvedValue(reply(200, []));
      vi.stubGlobal("fetch", fetchMock);
      const { result } = renderHook(() => useMode(), { wrapper: wrapper() });
      await waitFor(() => expect(result.current.isError).toBe(true));
      await vi.advanceTimersByTimeAsync(1100);
      await waitFor(() => expect(result.current.data).toBe("home"));
      expect(fetchMock.mock.calls.length).toBeGreaterThanOrEqual(2);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("useState", () => {
  it("a_reply_for_another_project_is_dropped", async () => {
    let releaseAlpha: (response: Response) => void = () => {};
    const alpha = new Promise<Response>((resolve) => {
      releaseAlpha = resolve;
    });
    const fetchMock = vi.fn((path: string) => {
      if (path === "api/projects") return Promise.resolve(reply(200, []));
      if (path === "api/projects/alpha/state") return alpha;
      return Promise.resolve(reply(200, { jobs: [{ id: "B1", stage: "build" }] }));
    });
    vi.stubGlobal("fetch", fetchMock);

    const { result, rerender } = renderHook(({ project }) => useState(project), {
      wrapper: wrapper(),
      initialProps: { project: "alpha" as string | null },
    });
    await waitFor(() =>
      expect(fetchMock.mock.calls.some(([path]) => path === "api/projects/alpha/state")).toBe(true),
    );

    rerender({ project: "beta" });
    await waitFor(() => expect(result.current.data?.jobs.map((j) => j.id)).toEqual(["B1"]));

    // The alpha reply now arrives late. Beta's view must not change.
    releaseAlpha(reply(200, { jobs: [{ id: "A1", stage: "build" }] }));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(result.current.data?.jobs.map((j) => j.id)).toEqual(["B1"]);
  });

  it("stays disabled in home mode while no project is selected", async () => {
    const fetchMock = vi.fn().mockResolvedValue(reply(200, []));
    vi.stubGlobal("fetch", fetchMock);
    const { result } = renderHook(() => useState(null), { wrapper: wrapper() });
    await waitFor(() => expect(fetchMock).toHaveBeenCalledWith("api/projects", expect.anything()));
    await waitFor(() => expect(fetchMock.mock.calls.length).toBe(1));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(result.current.fetchStatus).toBe("idle");
    expect(result.current.data).toBeUndefined();
    expect(fetchMock.mock.calls.every(([path]) => path === "api/projects")).toBe(true);
  });
});
