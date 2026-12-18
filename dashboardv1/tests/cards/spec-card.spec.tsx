import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { specCardSchema } from "@/api/schemas";
import { SpecCardView } from "@/features/cards/SpecCard";

afterEach(cleanup);

function spec(overrides: Record<string, unknown> = {}) {
  return specCardSchema.parse({
    series_id: "s1",
    title: "Big feature",
    goal: "Do the thing",
    stage: "build",
    stage_since: 100,
    plans: [],
    ...overrides,
  });
}

describe("spec card", () => {
  it("a_spec_card_lists_each_plan_state", () => {
    const states = ["waiting", "building", "review", "needs-human", "merged", "cancelled"];
    const plans = states.map((state, i) => ({
      job_id: `00${i}`,
      index: i + 1,
      title: `Plan ${state}`,
      state,
    }));
    render(<SpecCardView spec={spec({ plans })} />);
    for (const label of [
      "waiting",
      "building",
      "in review",
      "needs human",
      "merged",
      "cancelled",
    ]) {
      expect(screen.getByText(label, { selector: "li span" })).toBeTruthy();
    }
    expect(screen.getByText("6 plans")).toBeTruthy();
    expect(screen.getByRole("img", { name: "1 of 6 plans done" })).toBeTruthy();
    expect(screen.getByText("Big feature")).toBeTruthy();
    expect(screen.getByText("Do the thing")).toBeTruthy();
  });

  it("an_unknown_plan_state_reads_as_waiting", () => {
    const plans = [{ job_id: "001", index: 1, title: "x", state: "weird" }];
    render(<SpecCardView spec={spec({ plans, title: null })} />);
    expect(screen.getByText("waiting")).toBeTruthy();
    expect(screen.getByText("Spec s1")).toBeTruthy();
    expect(screen.getByText("1 plan")).toBeTruthy();
  });
});
