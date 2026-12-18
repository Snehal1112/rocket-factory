import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Estimate } from "@/features/cards/parts/Estimate";
import { makeJob } from "./helpers";

afterEach(cleanup);

const est = { group: "small", median: 280000, low: 220000, high: 370000, n: 4, n_approx: 0 };

describe("estimate", () => {
  it("the_estimate_line_matches_the_old_text", () => {
    render(<Estimate job={makeJob({ stage: "build", estimate: est })} />);
    expect(screen.getByText("Estimated 220K to 370K weighted (small, 4 jobs)")).toBeTruthy();
  });

  it("a_small_sample_says_few_jobs", () => {
    const few = { group: "all", median: 10, low: 10, high: 10, n: 1, n_approx: 0 };
    render(<Estimate job={makeJob({ estimate: few })} />);
    expect(
      screen.getByText("Estimated 10 to 10 weighted (all sizes, 1 job, few jobs)"),
    ).toBeTruthy();
  });

  it("a_merged_job_compares_the_cost_with_the_range", () => {
    const token_view = { weighted: 370001, raw: 1, budget: 1, fraction: 0, live: false };
    render(<Estimate job={makeJob({ stage: "merged", estimate: est, token_view })} />);
    expect(screen.getByText("Cost 370K, estimate 220K to 370K: above the range")).toBeTruthy();
  });

  it("no_estimate_shows_nothing", () => {
    expect(render(<Estimate job={makeJob()} />).container.firstChild).toBeNull();
  });
});
