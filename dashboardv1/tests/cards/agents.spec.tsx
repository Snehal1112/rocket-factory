import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { agentSchema } from "@/api/schemas";
import { Agents } from "@/features/cards/parts/Agents";

afterEach(cleanup);

function agent(extra: Record<string, unknown> = {}) {
  return agentSchema.parse({ agent_id: "a1", agent_type: "factory-builder", ...extra });
}

describe("agents", () => {
  it("a_running_agent_shows_its_tool_count_and_time", () => {
    const running = agent({
      status: "running",
      started_ts: 100,
      last_tool: "Edit",
      last_target: "src/App.tsx",
      tool_count: 14,
    });
    render(<Agents agents={[running]} now={190} />);
    expect(screen.getByText("builder")).toBeTruthy();
    expect(screen.getByText("running")).toBeTruthy();
    expect(screen.getByText("1m")).toBeTruthy();
    expect(screen.getByText("14 tools")).toBeTruthy();
    expect(screen.getByText("Edit src/App.tsx")).toBeTruthy();
    expect(screen.getByText("1 working")).toBeTruthy();
  });

  it("one_tool_call_uses_the_singular", () => {
    render(<Agents agents={[agent({ status: "running", tool_count: 1 })]} now={0} />);
    expect(screen.getByText("1 tool")).toBeTruthy();
  });

  it("an_agent_silent_for_ten_minutes_shows_stale", () => {
    const stale = agent({ status: "stale", started_ts: 0, last_tool: "Bash" });
    const { container } = render(<Agents agents={[stale]} now={700} />);
    expect(screen.getByText("stale")).toBeTruthy();
    expect(screen.getByText("Bash")).toBeTruthy();
    expect(container.querySelector("[data-agent=stale]")).not.toBeNull();
  });

  it("a_finished_agent_shows_its_last_message_and_an_odd_status_reads_done_but_counts_as_working", () => {
    const done = agent({ agent_type: "factory-ui-reviewer", status: "done", last_message: "OK" });
    const odd = agent({ agent_id: "a2", agent_type: "x", status: "weird" });
    render(<Agents agents={[done, odd]} now={0} />);
    expect(screen.getByText("OK")).toBeTruthy();
    expect(screen.getAllByText("done")).toHaveLength(2);
    expect(screen.getByText("1 working, 1 finished")).toBeTruthy();
  });

  it("the_list_keeps_the_users_choice_when_the_last_agent_finishes", () => {
    const running = agent({ status: "running" });
    const { container, rerender } = render(<Agents agents={[running]} now={0} />);
    const details = container.querySelector("details") as HTMLDetailsElement;
    expect(details.open).toBe(true);
    details.open = false;
    fireEvent(details, new Event("toggle"));
    rerender(<Agents agents={[agent({ status: "done" })]} now={0} />);
    expect(details.open).toBe(false);
    details.open = true;
    fireEvent(details, new Event("toggle"));
    rerender(<Agents agents={[running]} now={0} />);
    rerender(<Agents agents={[agent({ status: "done" })]} now={0} />);
    expect(details.open).toBe(true);
  });

  it("a_long_message_drops_the_cut_word_and_marks_the_cut", () => {
    const message = `brokenword ${"x ".repeat(160)}`;
    render(<Agents agents={[agent({ status: "done", last_message: message })]} now={0} />);
    expect(screen.getByText(/^… x x/)).toBeTruthy();
    expect(screen.queryByText(/brokenword/)).toBeNull();
  });

  it("no_agents_show_nothing", () => {
    const { container } = render(<Agents agents={[]} now={0} />);
    expect(container.firstChild).toBeNull();
  });

  it("the_list_is_open_while_an_agent_works_unless_the_job_merged", () => {
    const live = [agent({ status: "running" })];
    const { container, rerender } = render(<Agents agents={live} now={0} />);
    expect(container.querySelector("details")?.open).toBe(true);
    rerender(<Agents agents={live} now={0} merged />);
    expect(container.querySelector("details")?.open).toBe(false);
  });
});
