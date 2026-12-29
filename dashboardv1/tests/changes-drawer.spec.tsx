import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { ChangesDrawer } from "@/features/changes/ChangesDrawer";
import { Toaster } from "@/ui/toaster";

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

function drawer(onClose = () => {}, jobId = "148") {
  return (
    <QueryClientProvider client={client}>
      <ChangesDrawer project="alpha" jobId={jobId} onClose={onClose} />
    </QueryClientProvider>
  );
}

// The cell of a diff line. A line with a changed part has the text split over child elements, so
// the text is matched on the whole cell.
function codeLine(text: string) {
  return screen.getByText((_, node) => node?.tagName === "TD" && node.textContent === text);
}

// jsdom has no scrollIntoView. The stub records every call, with the element it was called on.
function stubScroll() {
  const scroll = vi.fn();
  Element.prototype.scrollIntoView = scroll;
  return scroll;
}

// The text of each file section that was scrolled to, in call order.
function scrolledSections(scroll: ReturnType<typeof vi.fn>): string[] {
  return (scroll.mock.contexts as HTMLElement[])
    .filter((node) => node.tagName === "SECTION")
    .map((node) => node.textContent ?? "");
}

type Fire = (entries: { target: Element; isIntersecting: boolean }[]) => void;

// jsdom has no IntersectionObserver. The stub keeps what each observer watches, so a test can fire
// an entry the way the browser does when a section scrolls into view.
class FakeObserver {
  static all: FakeObserver[] = [];
  targets = new Set<Element>();
  fire: Fire;
  constructor(callback: Fire) {
    this.fire = callback;
    FakeObserver.all.push(this);
  }
  observe(target: Element) {
    this.targets.add(target);
  }
  disconnect() {
    this.targets.clear();
  }
}

// The observer that still watches sections.
function liveObserver(): FakeObserver {
  const live = FakeObserver.all.filter((observer) => observer.targets.size > 0).at(-1);
  if (!live) throw new Error("no observer watches a section");
  return live;
}

function sectionOf(path: string): Element {
  const section = [...document.querySelectorAll("section")].find((node) =>
    node.textContent?.includes(path),
  );
  if (!section) throw new Error(`no section for ${path}`);
  return section;
}

function selectedPaths(): (string | null)[] {
  return screen
    .getAllByRole("option")
    .map((row) => (row.getAttribute("aria-selected") === "true" ? row.textContent : null));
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
  Reflect.deleteProperty(Element.prototype, "scrollIntoView");
  FakeObserver.all = [];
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
  });

  it("every_file_is_shown", async () => {
    stubApi(() => reply(200, MERGED));
    render(drawer());
    await screen.findByText("2 files");
    expect(screen.getByText("first b")).toBeTruthy();
    expect(codeLine("new a")).toBeTruthy();
    expect(screen.queryByText(/^@@/)).toBeNull();
  });

  it("a_click_and_the_arrows_move_the_selection", async () => {
    const scroll = stubScroll();
    stubApi(() => reply(200, MERGED));
    render(drawer());
    await screen.findByText("2 files");
    const selected = () =>
      screen.getAllByRole("option").map((row) => row.getAttribute("aria-selected"));
    fireEvent.click(screen.getAllByRole("option")[1] as HTMLElement);
    expect(selected()).toEqual(["false", "true"]);
    // The file is scrolled to the top of the column.
    expect(scrolledSections(scroll).at(-1)).toContain("src/a.rs");
    expect(scroll).toHaveBeenCalledWith({ block: "start" });
    fireEvent.keyDown(screen.getByRole("listbox"), { key: "ArrowUp" });
    expect(selected()).toEqual(["true", "false"]);
    expect(scrolledSections(scroll).at(-1)).toContain("docs/b.md");
    fireEvent.keyDown(screen.getByRole("listbox"), { key: "ArrowDown" });
    expect(selected()).toEqual(["false", "true"]);
    // The selection stops at the last file.
    fireEvent.keyDown(screen.getByRole("listbox"), { key: "ArrowDown" });
    expect(selected()).toEqual(["false", "true"]);
  });

  it("scrolling_marks_the_file_in_view", async () => {
    vi.stubGlobal("IntersectionObserver", FakeObserver);
    stubApi(() => reply(200, MERGED));
    render(drawer());
    await screen.findByText("2 files");
    expect(selectedPaths()[0]).toContain("b.md");
    act(() => liveObserver().fire([{ target: sectionOf("src/a.rs"), isIntersecting: true }]));
    expect(selectedPaths()[1]).toContain("a.rs");
    act(() =>
      liveObserver().fire([
        { target: sectionOf("src/a.rs"), isIntersecting: false },
        { target: sectionOf("docs/b.md"), isIntersecting: true },
      ]),
    );
    expect(selectedPaths()[0]).toContain("b.md");
  });

  it("a_file_added_by_a_reload_is_watched_and_the_others_keep_their_place", async () => {
    vi.stubGlobal("IntersectionObserver", FakeObserver);
    const added = { ...FILE_B, path: "aaa/c.md" };
    let files = [FILE_A, FILE_B];
    stubApi(() => reply(200, { ...MERGED, files }));
    render(drawer());
    await screen.findByText("2 files");
    files = [FILE_A, FILE_B, added];
    await act(() => client.invalidateQueries());
    await screen.findByText("3 files");
    // The new file sorts first, so src/a.rs moved from the second place to the third.
    act(() => liveObserver().fire([{ target: sectionOf("aaa/c.md"), isIntersecting: true }]));
    expect(selectedPaths()[0]).toContain("c.md");
    act(() =>
      liveObserver().fire([
        { target: sectionOf("aaa/c.md"), isIntersecting: false },
        { target: sectionOf("src/a.rs"), isIntersecting: true },
      ]),
    );
    expect(selectedPaths()[2]).toContain("a.rs");
  });

  it("the_diff_lines_keep_their_marks_and_numbers", async () => {
    stubApi(() => reply(200, { ...MERGED, files: [FILE_A] }));
    render(drawer());
    await screen.findByText("1 file");
    const lines = screen.getAllByRole("row");
    expect(lines.map((line) => line.textContent)).toEqual(["11keep a", "2−old a", "2+new a"]);
  });

  it("the_changed_words_of_a_pair_have_a_stronger_tint", async () => {
    stubApi(() => reply(200, { ...MERGED, files: [FILE_A] }));
    render(drawer());
    await screen.findByText("1 file");
    const marked = Array.from(document.querySelectorAll("td span")).map((node) => node.textContent);
    expect(marked).toEqual(["old", "new"]);
  });

  it("large_and_deleted_files_start_folded", async () => {
    const large = { ...FILE_B, path: "big.rs", added: 401 };
    const gone = { ...FILE_A, path: "gone.rs", status: "deleted" };
    stubApi(() => reply(200, { ...MERGED, files: [large, gone] }));
    render(drawer());
    await screen.findByText("2 files");
    expect(screen.queryByRole("table")).toBeNull();
    expect(screen.getByText("401 changed lines")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Show big.rs" }));
    expect(screen.getByRole("button", { name: "Hide big.rs" })).toBeTruthy();
    expect(screen.getByRole("table")).toBeTruthy();
  });

  it("choosing_a_folded_file_unfolds_it", async () => {
    const large = { ...FILE_B, path: "big.rs", added: 401 };
    stubApi(() => reply(200, { ...MERGED, files: [large, FILE_A] }));
    render(drawer());
    await screen.findByText("2 files");
    expect(screen.queryByText("first b")).toBeNull();
    const option = screen.getByRole("option", { name: /big\.rs/ });
    fireEvent.click(option);
    expect(screen.getByText("first b")).toBeTruthy();
    expect(option.getAttribute("aria-selected")).toBe("true");
  });

  it("the_commit_message_is_on_top", async () => {
    const messages = [{ subject: "feat: x", body: "why" }];
    stubApi(() => reply(200, { ...MERGED, messages }));
    render(drawer());
    await screen.findByText("2 files");
    const subject = screen.getByText("feat: x");
    expect(screen.getByText("why")).toBeTruthy();
    const first = screen.getByText("docs/b.md");
    expect(subject.compareDocumentPosition(first) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("a_long_body_can_be_expanded", async () => {
    const body = Array.from({ length: 12 }, (_, i) => `line ${i + 1}`).join("\n");
    stubApi(() => reply(200, { ...MERGED, messages: [{ subject: "feat: x", body }] }));
    render(drawer());
    await screen.findByText("2 files");
    expect(screen.queryByText(/line 12/)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Show more" }));
    expect(screen.getByText(/line 12/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Show less" }));
    expect(screen.queryByText(/line 12/)).toBeNull();
  });

  it("a_waiting_job_says_the_notes_are_not_the_final_message", async () => {
    const messages = [
      { subject: "Build the thing", body: "" },
      { subject: "Fix the thing", body: "round body" },
    ];
    stubApi(() => reply(200, { ...MERGED, source: "branch", commit: null, messages }));
    render(drawer());
    await screen.findByText("2 files");
    expect(
      screen.getByText(
        "Not merged yet. These are the builders' notes. The commit message is written at merge.",
      ),
    ).toBeTruthy();
    expect(screen.getByText("Build the thing")).toBeTruthy();
    expect(screen.getByText("Fix the thing")).toBeTruthy();
  });

  it("markup_in_a_message_is_shown_as_text", async () => {
    const messages = [{ subject: "feat: x", body: "<img src=x>" }];
    stubApi(() => reply(200, { ...MERGED, messages }));
    render(drawer());
    await screen.findByText("<img src=x>");
    expect(document.querySelector("img")).toBeNull();
  });

  it("a_reply_without_messages_still_shows_the_files", async () => {
    stubApi(() => reply(200, MERGED));
    render(drawer());
    await screen.findByText("2 files");
    expect(codeLine("new a")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Show more" })).toBeNull();
  });

  it("a_job_with_no_files_still_shows_its_message", async () => {
    const messages = [{ subject: "feat: x", body: "why" }];
    stubApi(() => reply(200, { ...MERGED, files: [], messages }));
    render(drawer());
    await screen.findByText("This job changed no files");
    expect(screen.getByText("feat: x")).toBeTruthy();
  });

  it("a_divider_counts_the_unchanged_lines", async () => {
    const file = { ...FILE_A, patch: "@@ -5 +5 @@ fn a()\n-a\n+b\n" };
    stubApi(() => reply(200, { ...MERGED, files: [file] }));
    render(drawer());
    await screen.findByText("1 file");
    expect(screen.getByText("4 unchanged lines fn a()")).toBeTruthy();
  });

  it("renamed_and_mode_only_files_say_so", async () => {
    const renamed = { ...FILE_A, path: "a.rs", status: "renamed", old_path: "o.rs", patch: "" };
    const mode = { ...FILE_A, path: "b.rs", patch: "" };
    stubApi(() => reply(200, { ...MERGED, files: [renamed, mode] }));
    render(drawer());
    await screen.findByText("Renamed, no line changes");
    expect(screen.getByText("No line changes")).toBeTruthy();
  });

  it("copy_path_copies_the_path", async () => {
    const writeText = vi.fn(() => Promise.resolve());
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    stubApi(() => reply(200, { ...MERGED, files: [FILE_A] }));
    render(drawer());
    await screen.findByText("1 file");
    fireEvent.click(screen.getByRole("button", { name: "Copy path" }));
    expect(writeText).toHaveBeenCalledWith("src/a.rs");
  });

  it("a_refused_copy_shows_a_toast_and_keeps_the_button", async () => {
    const writeText = vi.fn(() => Promise.reject(new Error("refused")));
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    document.execCommand = vi.fn().mockReturnValue(false);
    stubApi(() => reply(200, { ...MERGED, files: [FILE_A] }));
    render(
      <>
        {drawer()}
        <Toaster />
      </>,
    );
    await screen.findByText("1 file");
    fireEvent.click(screen.getByRole("button", { name: "Copy path" }));
    await screen.findByText("Copy failed. Select the path by hand.");
    expect(screen.getByRole("button", { name: "Copy path" })).toBeTruthy();
  });

  it("fold_state_starts_fresh_for_each_job", async () => {
    stubApi(() => reply(200, MERGED));
    // Job 149 is in the cache, so the panel swaps jobs without an unmount in between.
    client.setQueryData(["job-changes", "home", "alpha", "149"], { ...MERGED, messages: [] });
    const { rerender } = render(drawer());
    await screen.findByText("2 files");
    fireEvent.click(screen.getByRole("button", { name: "Hide docs/b.md" }));
    expect(screen.getByRole("button", { name: "Show docs/b.md" })).toBeTruthy();
    rerender(drawer(() => {}, "149"));
    expect(screen.getByRole("button", { name: "Hide docs/b.md" })).toBeTruthy();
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
