import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Project } from "@/api/types";
import { NewJobPanel } from "@/features/new-job/NewJobPanel";
import { buildCreateBody } from "@/lib/actions";

const READY: Project = { name: "alpha", status: "ready" };

function mount(project: Project | null, onCreated?: (job: string) => void) {
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <NewJobPanel project={project} onCreated={onCreated} />
    </QueryClientProvider>,
  );
}

function fill(label: RegExp, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("NewJobPanel", () => {
  it("create_sends_the_body_the_old_page_sent", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({ job: "12" })));
    vi.stubGlobal("fetch", fetchMock);
    const onCreated = vi.fn();
    mount(READY, onCreated);
    fireEvent.click(screen.getByText("New job"));
    fill(/Spec path/, " /s/spec.md ");
    fill(/Plans folder/, "/s/plans");
    fill(/Model/, "sonnet");
    fill(/Slug/, "my-slug");
    fireEvent.click(screen.getByLabelText("Run as series"));
    fireEvent.click(screen.getByLabelText("One job"));
    fireEvent.click(screen.getByRole("button", { name: "Create job" }));

    await waitFor(() => expect(onCreated).toHaveBeenCalledWith("12"));
    const expected = buildCreateBody({
      spec: "/s/spec.md",
      plans: "/s/plans",
      model: "sonnet",
      slug: "my-slug",
      run: true,
      series: false,
      oneJob: true,
    });
    expect(fetchMock.mock.calls[0][0]).toBe("api/projects/alpha/jobs");
    expect(JSON.parse(fetchMock.mock.calls[0][1].body)).toEqual(expected);
    // The spec, plans and slug clear after a create. The model stays.
    expect((screen.getByLabelText(/Spec path/) as HTMLInputElement).value).toBe("");
    expect((screen.getByLabelText(/Slug/) as HTMLInputElement).value).toBe("");
    expect((screen.getByLabelText(/Model/) as HTMLInputElement).value).toBe("sonnet");
  });

  it("refuses_a_relative_spec_path_without_a_request", () => {
    const fetchMock = vi.fn();
    vi.stubGlobal("fetch", fetchMock);
    mount(READY);
    fireEvent.click(screen.getByText("New job"));
    fill(/Spec path/, "spec.md");
    fill(/Plans folder/, "/s/plans");
    fireEvent.click(screen.getByRole("button", { name: "Create job" }));
    expect(screen.getByRole("alert").textContent).toContain("must be absolute");
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("the_new_job_panel_is_hidden_in_a_disabled_project", () => {
    const { container } = mount({ name: "alpha", status: "disabled", reason: "broken" });
    expect(container.innerHTML).toBe("");
    cleanup();
    expect(mount(null).container.innerHTML).toBe("");
  });
});
