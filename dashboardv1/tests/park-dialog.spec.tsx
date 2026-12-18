import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { jobSchema } from "@/api/schemas";
import type { Job } from "@/api/types";
import { useDirectAction } from "@/features/actions/useDirectAction";
import { writeErrorText } from "@/features/actions/useWrite";
import { CommandsPanel } from "@/features/commands/CommandsPanel";
import { ParkDialog } from "@/features/park/ParkDialog";
import { Toaster } from "@/ui/toaster";

const JOB = jobSchema.parse({ id: "7", stage: "needs-human", head: "abc123" });

const VIEW = {
  kind: "checks-failed",
  reason: "checks failed after 2 fix rounds",
  at: 1,
  next: ["factory rework 7 <note>"],
  parts: [
    {
      title: "Failing checks",
      source: "checks.md",
      text: "FAIL cargo check\n<img onerror=x>",
      truncated: true,
    },
  ],
};

function reply(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status });
}

// Mode detection asks for the project list first, so the stub answers it.
function stubApi(park: (init?: RequestInit) => Response) {
  const fetchMock = vi.fn((path: string, init?: RequestInit) =>
    Promise.resolve(path === "api/projects" ? reply(200, []) : park(init)),
  );
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

function Retrying() {
  const direct = useDirectAction();
  return (
    <ParkDialog
      project="alpha"
      jobId="7"
      onClose={() => {}}
      onRetry={() => direct.start("retry", JOB, "alpha")}
      retryBusy={direct.busy}
    />
  );
}

// Runs a retry for the given job and project and shows the write error the hook reports.
function DirectRetry({ job, project }: { job: Job; project: string }) {
  const direct = useDirectAction();
  return (
    <>
      <button type="button" onClick={() => void direct.start("retry", job, project)}>
        Retry
      </button>
      {direct.error ? <p role="alert">{writeErrorText(direct.error)}</p> : null}
    </>
  );
}

function mount(node: ReactNode) {
  return render(
    <QueryClientProvider client={new QueryClient()}>
      {node}
      <Toaster />
    </QueryClientProvider>,
  );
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
});

describe("ParkDialog", () => {
  it("shows the kind, the reason and the marked text as plain text", async () => {
    stubApi(() => reply(200, VIEW));
    const { container } = mount(<ParkDialog project="alpha" jobId="7" onClose={() => {}} />);
    await screen.findByText("checks failed after 2 fix rounds");
    expect(screen.getByText("Checks failed")).toBeTruthy();
    expect(screen.getByText("<img onerror=x>")).toBeTruthy();
    expect(container.querySelector("img")).toBeNull();
    expect(container.querySelectorAll("[data-hit]")).toHaveLength(1);
    expect(screen.getByText(/The start of this text was cut/)).toBeTruthy();
    expect(screen.getByText("factory rework 7 <note>")).toBeTruthy();
  });

  it("a_park_404_shows_plain_text", async () => {
    stubApi(() => reply(404, { error: "gone" }));
    mount(<ParkDialog project="alpha" jobId="7" onClose={() => {}} />);
    await screen.findByText("No details were recorded for this job.");
    expect(screen.queryByText("Try again")).toBeNull();
  });

  it("shows a load error and reloads on request", async () => {
    const fetchMock = stubApi(() => reply(500, { error: "boom" }));
    mount(<ParkDialog project="alpha" jobId="7" onClose={() => {}} />);
    await screen.findByText(/The details could not be loaded/);
    const before = fetchMock.mock.calls.length;
    fireEvent.click(screen.getByRole("button", { name: "Reload details" }));
    await waitFor(() => expect(fetchMock.mock.calls.length).toBeGreaterThan(before));
  });

  it("try_again_in_the_park_dialog_posts_a_retry", async () => {
    let release: () => void = () => {};
    const pending = new Promise<void>((resolve) => {
      release = resolve;
    });
    const fetchMock = vi.fn(async (path: string, init?: RequestInit) => {
      if (path === "api/projects") return reply(200, []);
      if (init?.method === "POST") {
        await pending;
        return reply(200, {});
      }
      return reply(200, VIEW);
    });
    vi.stubGlobal("fetch", fetchMock);
    mount(<Retrying />);
    const button = await screen.findByRole("button", { name: "Try again" });
    fireEvent.click(button);
    await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(true));
    fireEvent.click(button);
    release();
    await screen.findByText("Queued a retry of job 7");
    const posts = fetchMock.mock.calls.filter(([, init]) => init?.method === "POST");
    expect(posts).toHaveLength(1);
    expect(posts[0][0]).toBe("api/projects/alpha/jobs/7/retry");
  });

  it.each([
    ["an invalid job id", jobSchema.parse({ id: "7/../8", stage: "needs-human" }), "alpha"],
    ["an invalid project name", JOB, "../alpha"],
  ])("a_retry_with_%s_sends_nothing_and_shows_an_error", async (_case, job, project) => {
    const fetchMock = stubApi(() => reply(200, {}));
    mount(<DirectRetry job={job} project={project} />);
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe("api_error: The project or job id is not valid.");
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("scrolls_to_the_first_error_line_once", async () => {
    stubApi(() => reply(200, VIEW));
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;
    const client = new QueryClient();
    const { rerender } = render(
      <QueryClientProvider client={client}>
        <ParkDialog project="alpha" jobId="7" onClose={() => {}} />
      </QueryClientProvider>,
    );
    await screen.findByText("checks failed after 2 fix rounds");
    await waitFor(() => expect(scroll).toHaveBeenCalledTimes(1));
    rerender(
      <QueryClientProvider client={client}>
        <ParkDialog project="alpha" jobId="7" onClose={() => {}} moved />
      </QueryClientProvider>,
    );
    expect(screen.getByText(/no longer waiting/)).toBeTruthy();
    expect(scroll).toHaveBeenCalledTimes(1);
  });
});

describe("CommandsPanel", () => {
  it("copy_shows_a_toast", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    mount(<CommandsPanel />);
    fireEvent.click(screen.getByRole("button", { name: "factory status" }));
    await screen.findByText("Copied factory status");
    expect(writeText).toHaveBeenCalledWith("factory status");
  });

  it("a_failed_copy_shows_a_toast", async () => {
    const writeText = vi.fn().mockRejectedValue(new Error("refused"));
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    document.execCommand = vi.fn().mockReturnValue(false);
    mount(<CommandsPanel />);
    fireEvent.click(screen.getByRole("button", { name: "factory run" }));
    await screen.findByText("Copy failed. Select the command by hand.");
  });

  it("the_commands_list_matches_the_old_page", () => {
    mount(<CommandsPanel />);
    const terms = [...document.querySelectorAll("dt")].map((node) => node.textContent);
    const details = [...document.querySelectorAll("dd")].map((node) => node.textContent);
    expect(terms).toEqual([
      "/factory <feature>",
      "factory run",
      "factory approve <job-id>",
      "factory rework <job-id> <note>",
      "factory cancel <job-id>",
      "factory status",
    ]);
    expect(details).toEqual([
      "Start a job and write its plan",
      "Let the driver move jobs through their stages",
      "Release a job that is waiting for you",
      "Send a job back to the builder with a note",
      "Stop a job and clean it up",
      "List every job in the terminal",
    ]);
  });
});
