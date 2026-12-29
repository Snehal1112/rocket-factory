import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { ChangesDrawer } from "@/features/changes/ChangesDrawer";

const FILE_A = {
  path: "src/a.rs",
  old_path: null,
  status: "modified",
  added: 1,
  removed: 1,
  binary: false,
  patch: "@@ -1,2 +1,2 @@\n keep a\n-old a\n+new a\n",
  cut: false,
};

const FILE_B = {
  path: "docs/b.md",
  old_path: null,
  status: "added",
  added: 2,
  removed: 0,
  binary: false,
  patch: "@@ -0,0 +1,2 @@\n+first b\n+second b\n",
  cut: false,
};

const MERGED = { source: "merged", commit: "fe221cb", files: [FILE_A, FILE_B], omitted: 0 };

function reply(status: number, body: unknown): Response {
  return new Response(typeof body === "string" ? body : JSON.stringify(body), { status });
}

// Mode detection asks for the project list first, so the stub answers it.
function stubApi(changes: (path: string) => Response) {
  const fetchMock = vi.fn((path: string) =>
    Promise.resolve(path === "api/projects" ? reply(200, []) : changes(path)),
  );
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

let client = new QueryClient();

function drawer(onClose = () => {}) {
  return (
    <QueryClientProvider client={client}>
      <ChangesDrawer project="alpha" jobId="148" onClose={onClose} />
    </QueryClientProvider>
  );
}

// A button that opens the panel, as a job card does.
function Page() {
  const [open, setOpen] = useState(false);
  return (
    <QueryClientProvider client={client}>
      <button type="button" onClick={() => setOpen(true)}>
        Open
      </button>
      {open ? <ChangesDrawer project="alpha" jobId="148" onClose={() => setOpen(false)} /> : null}
    </QueryClientProvider>
  );
}

// jsdom has no showModal or close, so the stubs open and close the dialog the way the browser would.
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = function showModal() {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.close = function close() {
    this.removeAttribute("open");
  };
});

afterEach(() => {
  cleanup();
  client = new QueryClient();
  vi.unstubAllGlobals();
});

describe("ChangesDrawer", () => {
  it("it_lists_the_files_and_selects_the_first", async () => {
    stubApi(() => reply(200, MERGED));
    render(drawer());
    await screen.findByText("2 files");
    expect(screen.getByRole("heading", { name: "Job 148 changes" })).toBeTruthy();
    expect(screen.getByText("+3 −1")).toBeTruthy();
    expect(screen.getByText("Merged fe221cb")).toBeTruthy();
    // Files are in path order, so the docs file comes first.
    const rows = screen.getAllByRole("option");
    expect(rows.map((row) => row.getAttribute("aria-selected"))).toEqual(["true", "false"]);
    expect(rows[0]?.textContent).toContain("b.md");
    expect(screen.getByText("first b")).toBeTruthy();
    expect(screen.queryByText("new a")).toBeNull();
  });

  it("a_click_and_the_arrows_move_the_selection", async () => {
    stubApi(() => reply(200, MERGED));
    render(drawer());
    await screen.findByText("2 files");
    const rows = screen.getAllByRole("option");
    fireEvent.click(rows[1] as HTMLElement);
    expect(screen.getByText("new a")).toBeTruthy();
    expect(screen.queryByText("first b")).toBeNull();
    fireEvent.keyDown(screen.getByRole("listbox"), { key: "ArrowUp" });
    expect(screen.getByText("first b")).toBeTruthy();
    fireEvent.keyDown(screen.getByRole("listbox"), { key: "ArrowDown" });
    expect(screen.getByText("new a")).toBeTruthy();
    // The selection stops at the last file.
    fireEvent.keyDown(screen.getByRole("listbox"), { key: "ArrowDown" });
    expect(screen.getByText("new a")).toBeTruthy();
  });

  it("the_diff_lines_keep_their_marks_and_numbers", async () => {
    stubApi(() => reply(200, { ...MERGED, files: [FILE_A] }));
    render(drawer());
    await screen.findByText("1 file");
    const lines = screen.getAllByRole("row");
    expect(lines.map((line) => line.textContent)).toEqual([
      "@@ -1,2 +1,2 @@",
      "11keep a",
      "2−old a",
      "2+new a",
    ]);
  });

  it("an_unmerged_job_says_so", async () => {
    stubApi(() => reply(200, { ...MERGED, source: "branch", commit: null }));
    render(drawer());
    await screen.findByText("Not merged yet");
  });

  it("an_already_there_job_explains_itself", async () => {
    stubApi(() => reply(200, { source: "already-there", commit: null, files: [], omitted: 0 }));
    render(drawer());
    await screen.findByText("This job's files were already on the base branch");
    expect(screen.queryByText("This job changed no files")).toBeNull();
  });

  it("a_job_with_no_files_says_so", async () => {
    stubApi(() => reply(200, { source: "merged", commit: "fe221cb", files: [], omitted: 0 }));
    render(drawer());
    await screen.findByText("This job changed no files");
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("binary_and_cut_files_say_so", async () => {
    const binary = { ...FILE_B, path: "a.png", binary: true, patch: "", added: 0 };
    const cut = { ...FILE_A, path: "b.rs", cut: true };
    stubApi(() => reply(200, { ...MERGED, files: [binary, cut] }));
    render(drawer());
    await screen.findByText("Binary file, not shown");
    fireEvent.click(screen.getAllByRole("option")[1] as HTMLElement);
    expect(screen.getByText("This file is too large to show in full")).toBeTruthy();
  });

  it("omitted_files_are_counted", async () => {
    stubApi(() => reply(200, { ...MERGED, omitted: 7 }));
    render(drawer());
    await screen.findByText("9 files");
    expect(screen.getByText("7 more files are not listed")).toBeTruthy();
  });

  it("a_renamed_file_shows_its_old_path", async () => {
    const renamed = { ...FILE_A, status: "renamed", old_path: "src/old.rs" };
    stubApi(() => reply(200, { ...MERGED, files: [renamed] }));
    render(drawer());
    await screen.findByText("src/old.rs → src/a.rs");
  });

  it("markup_in_a_patch_is_shown_as_text", async () => {
    const markup = { ...FILE_A, patch: "@@ -0,0 +1 @@\n+<img src=x onerror=alert(1)>\n" };
    stubApi(() => reply(200, { ...MERGED, files: [markup] }));
    const { container } = render(drawer());
    await screen.findByText("<img src=x onerror=alert(1)>");
    expect(document.querySelector("img")).toBeNull();
    expect(container.querySelector("style")).toBeNull();
  });

  it("an_error_offers_try_again", async () => {
    let calls = 0;
    stubApi(() => {
      calls += 1;
      return calls === 1 ? reply(404, "No changes recorded for this job") : reply(200, MERGED);
    });
    render(drawer());
    await screen.findByText("No changes recorded for this job");
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await screen.findByText("2 files");
  });

  it("it_says_it_is_loading_until_the_reply_comes", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn((path: string) =>
        path === "api/projects" ? Promise.resolve(reply(200, [])) : new Promise<Response>(() => {}),
      ),
    );
    render(drawer());
    await screen.findByText("Loading the changes...");
  });

  it("closing_returns_the_focus_to_the_opener", async () => {
    stubApi(() => reply(200, MERGED));
    render(<Page />);
    const opener = screen.getByRole("button", { name: "Open" });
    opener.focus();
    fireEvent.click(opener);
    await screen.findByText("2 files");
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog", { hidden: true })).toBeNull();
    expect(document.activeElement).toBe(opener);
  });
});
