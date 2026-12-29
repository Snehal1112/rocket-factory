import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { JobCard } from "@/features/cards/JobCard";
import { Facts } from "@/features/cards/parts/Facts";
import { SpecWarning } from "@/features/cards/parts/SpecWarning";
import { makeJob } from "./helpers";

afterEach(cleanup);

describe("facts box", () => {
  it("the_facts_box_lists_the_fields_and_leaves_out_empty_ones", () => {
    const job = makeJob({
      branch: "factory/001-x",
      worktree: "/tmp/wt",
      dir: "/tmp/job",
      builder_id: "",
      slug: "x",
    });
    render(<Facts job={job} />);
    expect(screen.getByText("Branch and files")).toBeTruthy();
    expect(screen.getByText("factory/001-x")).toBeTruthy();
    expect(screen.getByText("/tmp/wt")).toBeTruthy();
    expect(screen.getByText("/tmp/job")).toBeTruthy();
    expect(screen.getByText("slug")).toBeTruthy();
    expect(screen.queryByText("builder")).toBeNull();
  });

  it("a_job_with_no_fields_has_no_facts_box", () => {
    render(<Facts job={makeJob({ slug: "" })} />);
    expect(screen.queryByText("Branch and files")).toBeNull();
  });

  it("a_spec_stage_job_hides_the_facts_box", () => {
    const job = makeJob({ stage: "spec", branch: "factory/001-x" });
    render(<JobCard job={job} now={0} onPark={() => {}} onCost={() => {}} onChanges={() => {}} />);
    expect(screen.queryByText("Branch and files")).toBeNull();
  });
});

describe("spec warning", () => {
  it("the_warning_counts_its_parts_and_opens_on_a_parked_job", () => {
    const parked = makeJob({ stage: "needs-human", spec_warning: "one; two; ; three" });
    const { container, rerender } = render(<SpecWarning job={parked} />);
    expect(screen.getByText("Spec warnings (3)")).toBeTruthy();
    expect((container.querySelector("details") as HTMLDetailsElement).open).toBe(true);
    rerender(<SpecWarning job={makeJob({ stage: "build", spec_warning: "one" })} />);
    expect((container.querySelector("details") as HTMLDetailsElement).open).toBe(false);
  });

  it("no_warning_shows_no_box", () => {
    render(<SpecWarning job={makeJob()} />);
    expect(screen.queryByText(/Spec warnings/)).toBeNull();
  });
});
