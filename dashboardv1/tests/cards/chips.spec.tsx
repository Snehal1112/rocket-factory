import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { specCardSchema } from "@/api/schemas";
import { Chips } from "@/features/cards/parts/Chips";
import { makeJob } from "./helpers";

afterEach(cleanup);

const spec = (title: string) =>
  specCardSchema.parse({ series_id: "S2", title, stage: "build", plans: [] });

describe("chips", () => {
  it("a_series_job_shows_plan_k_of_n_clamped", () => {
    const { rerender } = render(<Chips job={makeJob({ series: { index: 2, total: 4 } })} />);
    expect(screen.getByText("plan 2 of 4")).toBeTruthy();
    rerender(<Chips job={makeJob({ series: { index: 9, total: 4 } })} />);
    expect(screen.getByText("plan 4 of 4")).toBeTruthy();
    rerender(<Chips job={makeJob({ series: { index: 0, total: 4 } })} />);
    expect(screen.getByText("plan 1 of 4")).toBeTruthy();
  });

  it("a_one_plan_series_and_a_plain_job_show_no_chip", () => {
    const { container, rerender } = render(
      <Chips job={makeJob({ series: { index: 1, total: 1, id: "S1" } })} />,
    );
    expect(container.textContent).toBe("");
    rerender(<Chips job={makeJob()} />);
    expect(container.textContent).toBe("");
  });

  it("the_provider_and_issue_chips_show_only_when_set", () => {
    const { container, rerender } = render(<Chips job={makeJob({ provider: "codex" })} />);
    expect(screen.getByText("codex").title).toBe("Agent CLI");
    rerender(<Chips job={makeJob({ intake_issue: 7 })} />);
    expect(screen.getByText("issue #7")).toBeTruthy();
    rerender(<Chips job={makeJob({ intake_issue: 0, provider: "" })} />);
    expect(container.textContent).toBe("");
  });

  it("the_spec_chip_names_the_spec_title_in_its_tooltip", () => {
    const job = makeJob({ series: { index: 2, total: 5, id: "S2" } });
    render(<Chips job={job} specs={[spec("Baseline benches")]} />);
    expect(screen.getByText("spec S2").title).toBe("Spec S2: Baseline benches");
  });

  it("the_spec_chip_works_without_a_title_and_is_left_out_for_old_jobs", () => {
    const job = makeJob({ series: { index: 2, total: 5, id: "S2" } });
    const { rerender } = render(<Chips job={job} />);
    expect(screen.getByText("spec S2").title).toBe("Spec S2");
    rerender(<Chips job={makeJob({ series: { index: 2, total: 5 } })} />);
    expect(screen.queryByText(/^spec /)).toBeNull();
  });
});
