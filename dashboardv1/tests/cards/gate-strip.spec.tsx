import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { GateStrip } from "@/features/cards/parts/GateStrip";
import { gatesOf, makeJob } from "./helpers";

afterEach(cleanup);

const marks = (container: HTMLElement) =>
  Array.from(container.querySelectorAll("summary [data-gate]")).map((m) =>
    m.getAttribute("data-gate"),
  );

describe("gate strip", () => {
  it("the_strip_has_18_marks_in_card_order", () => {
    const job = makeJob({ gates: gatesOf({ "builder-guard": "pass" }) });
    const { container } = render(<GateStrip job={job} />);
    expect(marks(container)).toEqual([
      "spec-check",
      "spec-review",
      "series",
      "machine",
      "builder-guard",
      "builder",
      "checks",
      "format",
      "lint",
      "no-checks",
      "no-tests",
      "budget",
      "diff-cap",
      "review",
      "risk",
      "final-gate",
      "merge",
      "approve",
    ]);
  });

  it("a_job_without_a_gate_record_hides_the_strip", () => {
    expect(render(<GateStrip job={makeJob({ gates: null })} />).container.firstChild).toBeNull();
    expect(render(<GateStrip job={makeJob()} />).container.firstChild).toBeNull();
    const empty = { list: [], stopped_at: null };
    expect(render(<GateStrip job={makeJob({ gates: empty })} />).container.firstChild).toBeNull();
  });

  it("each_state_has_its_own_mark_and_an_unknown_one_is_not_reached", () => {
    const states = {
      "spec-check": "pass",
      "spec-review": "fail",
      series: "note",
      machine: "waived",
      "builder-guard": "skipped",
      builder: "running",
      checks: "waiting",
      format: "interrupted",
      lint: "odd",
    };
    const { container } = render(<GateStrip job={makeJob({ gates: gatesOf(states) })} />);
    const mark = (gate: string) =>
      container.querySelector(`summary [data-gate=${gate}]`)?.getAttribute("data-state");
    expect(mark("spec-check")).toBe("pass");
    expect(mark("spec-review")).toBe("fail");
    expect(mark("series")).toBe("note");
    expect(mark("machine")).toBe("waived");
    expect(mark("builder-guard")).toBe("skipped");
    expect(mark("builder")).toBe("running");
    expect(mark("checks")).toBe("waiting");
    expect(mark("format")).toBe("interrupted");
    expect(mark("lint")).toBe("not-reached");
    expect(mark("approve")).toBe("not-reached");
  });

  it("a_waived_gate_is_marked_waived", () => {
    const job = makeJob({ stage: "merged", gates: gatesOf({ risk: "waived", merge: "pass" }) });
    const { container } = render(<GateStrip job={job} />);
    expect(container.querySelector("summary [data-gate=risk]")?.getAttribute("data-state")).toBe(
      "waived",
    );
    expect(screen.getByText("1 passed · 1 note")).toBeTruthy();
    expect(screen.queryByText(/failed/)).toBeNull();
  });

  it("the_summary_counts_reached_gates_while_running", () => {
    const states = { "spec-check": "pass", "spec-review": "skipped", series: "running" };
    render(<GateStrip job={makeJob({ stage: "build", gates: gatesOf(states) })} />);
    expect(screen.getByText("3 / 18")).toBeTruthy();
  });

  it("the_summary_names_the_stopped_gate_and_the_list_opens", () => {
    const job = makeJob({
      stage: "needs-human",
      park_summary: "checks failed",
      gates: gatesOf({ checks: "fail" }, "checks"),
    });
    const { container } = render(<GateStrip job={job} />);
    expect(screen.getByText("stopped at checks")).toBeTruthy();
    expect(container.querySelector("details")?.open).toBe(true);
    const row = container.querySelector("[data-row=checks]") as HTMLElement;
    expect(row.textContent).toContain("checks detail");
    expect(row.textContent).toContain("checks failed");
  });

  it("a_running_card_keeps_the_list_closed", () => {
    const job = makeJob({ stage: "build", gates: gatesOf({ builder: "pass" }) });
    const { container } = render(<GateStrip job={job} />);
    expect(container.querySelector("details")?.open).toBe(false);
  });

  it("a_merged_job_shows_no_stop_reason_and_a_cancelled_one_says_so", () => {
    const merged = makeJob({
      stage: "merged",
      park_summary: "checks failed",
      gates: gatesOf({ checks: "pass" }, "checks"),
    });
    expect(render(<GateStrip job={merged} />).container.textContent).not.toContain("stopped at");
    cleanup();
    const cancelled = makeJob({
      stage: "needs-human",
      cancelled: true,
      gates: gatesOf({ checks: "fail" }, "checks"),
    });
    render(<GateStrip job={cancelled} />);
    expect(screen.getByText("cancelled")).toBeTruthy();
  });

  it("history_and_text_are_shown_as_text", () => {
    const states = gatesOf({ checks: "pass" });
    states.list[6].detail = "<img src=x>";
    states.list[6].history = "round 1 failed";
    const { container } = render(<GateStrip job={makeJob({ gates: states })} />);
    expect(container.querySelector("img")).toBeNull();
    expect(container.querySelector("[data-row=checks]")?.textContent).toContain(
      "<img src=x> (round 1 failed)",
    );
  });
});
