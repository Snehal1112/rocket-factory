import { cleanup, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import type { Project } from "@/api/types";
import { ProjectNote } from "@/features/projects/ProjectNote";
import { ProjectTabs } from "@/features/projects/ProjectTabs";
import { selectProject } from "@/features/projects/rules";
import { useSelectedProject } from "@/features/projects/useSelectedProject";

const LIST: Project[] = [
  { name: "zeta", status: "ready" },
  { name: "alpha", status: "disabled", reason: "project.toml is broken" },
  { name: "mid", status: "busy" },
];

afterEach(() => {
  cleanup();
  sessionStorage.clear();
});

describe("selectProject", () => {
  it("keeps a choice that still exists", () => {
    expect(selectProject(LIST, "mid")).toBe("mid");
  });

  it("falls back to the first usable project by name", () => {
    expect(selectProject(LIST, null)).toBe("mid");
    expect(selectProject(LIST, "gone")).toBe("mid");
    const off = (name: string): Project => ({ name, status: "disabled" });
    expect(selectProject([off("b"), off("a")], null)).toBe("a");
    expect(selectProject([], "x")).toBeNull();
  });
});

describe("ProjectTabs", () => {
  it("orders by name, marks the selected tab and flags disabled and busy", () => {
    render(<ProjectTabs projects={LIST} selected="mid" onSelect={() => {}} />);
    const tabs = screen.getAllByRole("tab");
    expect(tabs.map((tab) => tab.firstChild?.textContent)).toEqual(["alpha", "mid", "zeta"]);
    expect(tabs[1].getAttribute("aria-selected")).toBe("true");
    expect(tabs[0].getAttribute("aria-selected")).toBe("false");
    expect(tabs[0].textContent).toContain("disabled: project.toml is broken");
    expect(tabs[0].getAttribute("title")).toBe("project.toml is broken");
    expect(tabs[1].textContent).toContain("busy");
  });

  it("escapes names and reasons", () => {
    const hostile: Project[] = [
      { name: 'a"<b>', status: "disabled", reason: "<script>x</script>" },
    ];
    const { container } = render(
      <ProjectTabs projects={hostile} selected={null} onSelect={() => {}} />,
    );
    expect(container.querySelector("script")).toBeNull();
    expect(container.querySelector("b")).toBeNull();
  });

  it("shows nothing for no projects", () => {
    const { container } = render(<ProjectTabs projects={[]} selected={null} onSelect={() => {}} />);
    expect(container.innerHTML).toBe("");
  });

  it("reports the tab that is chosen", () => {
    const seen: string[] = [];
    render(<ProjectTabs projects={LIST} selected="mid" onSelect={(name) => seen.push(name)} />);
    fireEvent.mouseDown(screen.getByRole("tab", { name: /zeta/ }));
    expect(new Set(seen)).toEqual(new Set(["zeta"]));
  });
});

describe("ProjectNote", () => {
  it("explains a project that cannot take work", () => {
    render(<ProjectNote project={LIST[1]} />);
    expect(screen.getByText(/project.toml is broken/)).toBeTruthy();
  });

  it("is empty for a usable project or none", () => {
    const first = render(<ProjectNote project={LIST[0]} />);
    expect(first.container.innerHTML).toBe("");
    const second = render(<ProjectNote project={null} />);
    expect(second.container.innerHTML).toBe("");
  });
});

describe("useSelectedProject", () => {
  it("the_selected_tab_survives_a_reload", () => {
    sessionStorage.setItem("factory-project", "zeta");
    const { result } = renderHook(() => useSelectedProject(LIST));
    expect(result.current[0]).toBe("zeta");
  });

  it("stores the choice and the fallback", () => {
    const { result } = renderHook(() => useSelectedProject(LIST));
    expect(result.current[0]).toBe("mid");
    expect(sessionStorage.getItem("factory-project")).toBe("mid");
    result.current[1]("zeta");
    const again = renderHook(() => useSelectedProject(LIST));
    expect(again.result.current[0]).toBe("zeta");
  });
});
