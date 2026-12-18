import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { jobSchema } from "@/api/schemas";
import { ActionDialog, type ActionRequest } from "@/features/actions/ActionDialog";
import { useDirectAction } from "@/features/actions/useDirectAction";
import { buildReworkBody } from "@/lib/actions";
import { Toaster } from "@/ui/toaster";

const JOB = jobSchema.parse({ id: "7", stage: "needs-human", head: "abc123" });

function reply(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status });
}

function mount(request: ActionRequest, onDone = () => {}) {
  const client = new QueryClient();
  return render(
    <QueryClientProvider client={client}>
      <ActionDialog request={request} onClose={() => {}} onDone={onDone} />
      <Toaster />
    </QueryClientProvider>,
  );
}

function Retry() {
  const direct = useDirectAction();
  return (
    <button
      type="button"
      disabled={direct.busy}
      onClick={() => direct.start("retry", JOB, "alpha")}
    >
      Retry
    </button>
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

describe("ActionDialog", () => {
  it("a_bad_rework_note_is_refused", () => {
    const fetchMock = vi.fn();
    vi.stubGlobal("fetch", fetchMock);
    mount({ kind: "rework", job: JOB, project: "alpha" });
    const confirm = screen.getByRole("button", { name: "Confirm" });
    const note = screen.getByLabelText(/Note for the builder/);

    fireEvent.click(confirm);
    expect(screen.getByRole("alert").textContent).toBe("Write a note for the builder.");

    // A text input drops line breaks, so the one-line rule is pinned on the builder instead.
    expect(buildReworkBody("one\ntwo")).toEqual({ error: "The note must be one line." });
    fireEvent.change(note, { target: { value: "   " } });
    fireEvent.click(confirm);
    expect(screen.getByRole("alert").textContent).toBe("Write a note for the builder.");

    fireEvent.change(note, { target: { value: "x".repeat(201) } });
    fireEvent.click(confirm);
    expect(screen.getByRole("alert").textContent).toBe("The note is 201 characters, 200 at most.");
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("cancel_needs_force_for_a_live_lease", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(
        reply(409, { error: { code: "job_lease_live", message: "The job holds a live lease." } }),
      )
      .mockResolvedValueOnce(reply(200, {}));
    vi.stubGlobal("fetch", fetchMock);
    mount({ kind: "cancel", job: JOB, project: "alpha" });

    fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    await screen.findByText("job_lease_live: The job holds a live lease.");
    expect(JSON.parse(fetchMock.mock.calls[0][1].body)).toEqual({});

    fireEvent.click(screen.getByRole("checkbox", { name: /Force/ }));
    fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    await waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(2));
    expect(fetchMock.mock.calls[1][0]).toBe("api/projects/alpha/jobs/7/cancel");
    expect(JSON.parse(fetchMock.mock.calls[1][1].body)).toEqual({ force: true });
  });

  it("a_write_error_shows_its_code_in_the_dialog", async () => {
    vi.stubGlobal(
      "fetch",
      vi
        .fn()
        .mockResolvedValue(
          reply(504, { error: { code: "api_timeout", message: "It may have completed." } }),
        ),
    );
    mount({ kind: "rework", job: JOB, project: "alpha" });
    fireEvent.change(screen.getByLabelText(/Note for the builder/), {
      target: { value: "fix it" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    await screen.findByText("api_timeout: It may have completed.");
  });

  it("the_buttons_are_disabled_while_a_write_runs", async () => {
    let finish: (response: Response) => void = () => {};
    const fetchMock = vi.fn().mockReturnValue(
      new Promise<Response>((resolve) => {
        finish = resolve;
      }),
    );
    vi.stubGlobal("fetch", fetchMock);
    const onDone = vi.fn();
    mount({ kind: "rework", job: JOB, project: "alpha" }, onDone);
    fireEvent.change(screen.getByLabelText(/Note for the builder/), {
      target: { value: "fix it" },
    });
    const confirm = screen.getByRole("button", { name: "Confirm" });

    fireEvent.click(confirm);
    await waitFor(() => expect((confirm as HTMLButtonElement).disabled).toBe(true));
    fireEvent.click(confirm);
    expect(fetchMock).toHaveBeenCalledTimes(1);

    finish(reply(200, {}));
    await waitFor(() => expect((confirm as HTMLButtonElement).disabled).toBe(false));
    expect(onDone).toHaveBeenCalledTimes(1);
    expect(screen.getByText("Sent job 7 back")).toBeTruthy();
  });

  it("an_override_sends_the_reason_and_the_commit", async () => {
    const fetchMock = vi.fn().mockResolvedValue(reply(200, {}));
    vi.stubGlobal("fetch", fetchMock);
    mount({ kind: "override", job: JOB, project: "alpha" });
    fireEvent.change(screen.getByLabelText(/Why merge with failed checks/), {
      target: { value: "flaky" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Approve anyway" }));
    await waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
    expect(fetchMock.mock.calls[0][0]).toBe("api/projects/alpha/jobs/7/approve");
    expect(JSON.parse(fetchMock.mock.calls[0][1].body)).toEqual({
      override_reason: "flaky",
      head: "abc123",
    });
  });
});

describe("useDirectAction", () => {
  it("retry_posts_without_a_dialog_and_toasts_queued", async () => {
    const fetchMock = vi.fn().mockResolvedValue(reply(200, {}));
    vi.stubGlobal("fetch", fetchMock);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <Retry />
        <Toaster />
      </QueryClientProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    await screen.findByText("Queued a retry of job 7");
    expect(fetchMock.mock.calls[0][0]).toBe("api/projects/alpha/jobs/7/retry");
    expect(fetchMock.mock.calls[0][1].body).toBeUndefined();
    expect(document.querySelector("dialog")).toBeNull();
  });
});
