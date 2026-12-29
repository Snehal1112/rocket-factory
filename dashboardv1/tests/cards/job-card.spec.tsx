import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useDirectAction } from "@/features/actions/useDirectAction";
import { JobCard } from "@/features/cards/JobCard";
import { ReviewChips } from "@/features/cards/parts/ReviewChips";
import { TokenBar } from "@/features/cards/parts/TokenBar";
import { CopyChip } from "@/features/commands/CopyChip";
import { Toaster } from "@/ui/toaster";
import { gatesOf, makeJob } from "./helpers";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const plan = {
  title: "Add `board` view",
  goal: "Show the board.",
  tasks: [
    { number: 1, title: "First", status: "done" },
    { number: 2, title: "Second", status: "active" },
    { number: 3, title: "Third", status: "bogus" },
  ],
};

function renderCard(job = makeJob(), extra: Partial<Parameters<typeof JobCard>[0]> = {}) {
  return render(
    <JobCard
      job={job}
      now={200}
      onAction={() => {}}
      onPark={() => {}}
      onCost={() => {}}
      onChanges={() => {}}
      {...extra}
    />,
  );
}

// A card whose retry button posts, as the page wires it.
function RetryCard({ job }: { job: ReturnType<typeof makeJob> }) {
  const direct = useDirectAction();
  return (
    <JobCard
      job={job}
      now={0}
      onPark={() => {}}
      onCost={() => {}}
      onChanges={() => {}}
      onAction={(action) => {
        if (action === "retry") void direct.start("retry", job, "alpha");
      }}
    />
  );
}

describe("job card", () => {
  it("a_bare_job_renders_a_short_card", () => {
    renderCard(makeJob({ feature: "Do it" }));
    expect(screen.getByText("Do it")).toBeTruthy();
    expect(screen.getByText("No task list found")).toBeTruthy();
    expect(screen.queryByText("Tasks")).toBeNull();
    expect(screen.getByText("round 0")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Cancel" })).toBeTruthy();
  });

  it("a_parked_job_shows_the_park_button", () => {
    const onPark = vi.fn();
    renderCard(
      makeJob({ stage: "needs-human", has_park: true, park_kind: "checks-failed", reason: "boom" }),
      { onPark },
    );
    fireEvent.click(screen.getByRole("button", { name: "See what went wrong" }));
    expect(onPark).toHaveBeenCalledWith("001");
    expect(screen.getByText("Checks failed")).toBeTruthy();
    expect(screen.getByText("boom")).toBeTruthy();
  });

  it("a_job_without_a_park_record_has_no_park_button", () => {
    renderCard(makeJob({ stage: "needs-human", has_park: false }));
    expect(screen.queryByRole("button", { name: "See what went wrong" })).toBeNull();
  });

  it("the_cost_button_opens_the_job", () => {
    const onCost = vi.fn();
    renderCard(makeJob(), { onCost });
    fireEvent.click(screen.getByRole("button", { name: "Cost of job 001" }));
    expect(onCost).toHaveBeenCalledWith("001");
  });

  it("a_job_that_has_not_started_has_no_cost_button", () => {
    renderCard(makeJob({ stage: "spec" }));
    expect(screen.queryByRole("button", { name: "Cost of job 001" })).toBeNull();
  });

  it("the_cost_button_shows_without_actions", () => {
    renderCard(makeJob(), { onAction: undefined });
    expect(screen.getByRole("button", { name: "Cost of job 001" })).toBeTruthy();
  });

  it("a_job_with_a_head_has_a_changes_button", () => {
    const onChanges = vi.fn();
    renderCard(makeJob({ head: "fe221cb" }), { onChanges });
    fireEvent.click(screen.getByRole("button", { name: "Changes of job 001" }));
    expect(onChanges).toHaveBeenCalledWith("001");
  });

  it("a_job_without_a_head_has_none", () => {
    renderCard(makeJob());
    expect(screen.queryByRole("button", { name: "Changes of job 001" })).toBeNull();
  });

  it("a_merged_job_shows_all_tasks_done_and_no_actions", () => {
    const merged = { ...plan, tasks: plan.tasks.map((task) => ({ ...task, status: "done" })) };
    renderCard(makeJob({ stage: "merged", plan: merged }));
    expect(screen.getByText("3/3 tasks done")).toBeTruthy();
    expect(screen.getAllByText("done")).toHaveLength(3);
    expect(screen.queryByRole("button", { name: /Approve|Rework|Cancel|Retry/ })).toBeNull();
  });

  it("the_plan_title_goal_and_task_states_show", () => {
    renderCard(makeJob({ plan }));
    expect(screen.getByText("board").tagName).toBe("CODE");
    expect(screen.getByText("Show the board.")).toBeTruthy();
    expect(screen.getByText("building")).toBeTruthy();
    // An unknown status reads as waiting.
    expect(screen.getByText("waiting")).toBeTruthy();
    expect(screen.getByText("1/3 tasks done")).toBeTruthy();
  });

  it("the_round_is_shown_against_the_maximum", () => {
    const { container } = renderCard(makeJob({ round: 9 }));
    expect(screen.getByText("round 9")).toBeTruthy();
    expect(container.querySelectorAll("[data-pip]")).toHaveLength(6);
    expect(container.querySelectorAll("[data-pip=on]")).toHaveLength(6);
  });

  it("a_low_round_draws_two_pips", () => {
    const { container } = renderCard(makeJob({ round: 1 }));
    expect(container.querySelectorAll("[data-pip]")).toHaveLength(2);
    expect(container.querySelectorAll("[data-pip=on]")).toHaveLength(1);
  });

  it("the_durations_name_each_stage_and_mark_the_current_one", () => {
    renderCard(
      makeJob({
        stage_durations: [
          { stage: "spec", seconds: 90, current: false },
          { stage: "build", seconds: 3700, current: true },
          { stage: "weird", seconds: 5, current: false },
        ],
      }),
    );
    expect(screen.getByText("Spec 1m")).toBeTruthy();
    expect(screen.getByText("Build 1h 01m").dataset.now).toBeDefined();
    expect(screen.queryByText(/weird/)).toBeNull();
  });

  it("an_open_changes_review_shows_the_notice_and_a_waive_approve", () => {
    const onAction = vi.fn();
    const job = makeJob({
      stage: "needs-human",
      reviews: { code: "changes" },
      last_review: { round: 1, verdict: "changes", blockers: 2 },
    });
    renderCard(job, { onAction });
    expect(screen.getByText("The review asked for changes (2 blockers).")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Approve" }));
    expect(onAction).toHaveBeenCalledWith("waive", job);
  });

  it("failed_checks_offer_approve_anyway", () => {
    const onAction = vi.fn();
    const job = makeJob({
      stage: "needs-human",
      park_kind: "checks-failed",
      reviews: { code: "pass" },
    });
    renderCard(job, { onAction });
    fireEvent.click(screen.getByRole("button", { name: "Approve anyway" }));
    expect(onAction).toHaveBeenCalledWith("override", job);
  });

  it("a_plain_action_button_calls_onAction", () => {
    const onAction = vi.fn();
    const job = makeJob({ stage: "needs-human", park_resume: "build", park_kind: "other" });
    renderCard(job, { onAction });
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(onAction).toHaveBeenCalledWith("retry", job);
  });

  it("without_onAction_a_card_has_no_buttons", () => {
    renderCard(makeJob(), { onAction: undefined });
    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
  });

  it("a_waiting_machine_shows_its_reason", () => {
    renderCard(makeJob({ machine_wait: " disk full " }));
    expect(screen.getByText("waiting: disk full")).toBeTruthy();
  });

  it("needs_human_shows_approve_rework_and_cancel", () => {
    renderCard(makeJob({ stage: "needs-human", reviews: { code: "pass" } }));
    const names = screen.getAllByRole("button").map((button) => button.textContent);
    expect(names.filter((name) => ["Approve", "Rework", "Cancel"].includes(name ?? ""))).toEqual([
      "Approve",
      "Rework",
      "Cancel",
    ]);
    expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
    expect(screen.getByRole("button", { name: "factory approve 001" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "factory rework 001 <note>" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "factory cancel 001" })).toBeTruthy();
  });

  it("retry_shows_a_button_and_a_copy_chip", () => {
    renderCard(makeJob({ stage: "needs-human", park_resume: "build", park_kind: "other" }));
    const buttons = screen.getAllByRole("button").map((button) => button.textContent);
    expect(buttons.indexOf("Retry")).toBeLessThan(buttons.indexOf("Rework"));
    expect(screen.getByRole("button", { name: "factory retry 001" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^factory approve/ })).toBeNull();
  });

  it("retry_posts_and_toasts_queued", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);
    const job = makeJob({ stage: "needs-human", park_resume: "build", park_kind: "other" });
    render(
      <QueryClientProvider client={new QueryClient()}>
        <RetryCard job={job} />
        <Toaster />
      </QueryClientProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    await screen.findByText("Queued a retry of job 001");
    expect(fetchMock.mock.calls[0][0]).toBe("api/projects/alpha/jobs/001/retry");
  });

  it("the_approve_button_reads_approve_anyway_when_blocked", () => {
    renderCard(makeJob({ stage: "needs-human", park_kind: "checks-failed" }));
    expect(screen.getByRole("button", { name: "Approve anyway" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Approve" })).toBeNull();
  });

  it("a_job_with_a_gate_record_shows_the_strip_instead_of_the_review_chips", () => {
    const { container } = renderCard(
      makeJob({ stage: "review", gates: gatesOf({ review: "running" }) }),
    );
    expect(container.querySelector("[data-gate]")).not.toBeNull();
    expect(screen.queryByText("code pending")).toBeNull();
    cleanup();
    renderCard(makeJob({ stage: "review", gates: null }));
    expect(screen.getByText("code pending")).toBeTruthy();
  });

  it("the_card_head_estimate_and_agents_show", () => {
    const estimate = { group: "small", median: 2, low: 1000, high: 2000, n: 5, n_approx: 0 };
    const job = makeJob({
      provider: "codex",
      estimate,
      agents: [{ agent_id: "a", agent_type: "factory-builder", status: "running", tool_count: 2 }],
      series: { index: 1, total: 2, id: "S1" },
    });
    renderCard(job);
    expect(screen.getByText("codex")).toBeTruthy();
    expect(screen.getByText("plan 1 of 2")).toBeTruthy();
    expect(screen.getByText("Estimated 1K to 2K weighted (small, 5 jobs)")).toBeTruthy();
    expect(screen.getByText("Agent activity")).toBeTruthy();
  });

  it("a_plan_that_has_not_started_hides_the_agents_and_the_estimate_stays", () => {
    const estimate = { group: "small", median: 2, low: 1000, high: 2000, n: 5, n_approx: 0 };
    const agents = [{ agent_id: "a", agent_type: "factory-builder", status: "running" }];
    renderCard(makeJob({ stage: "spec", estimate, agents }));
    expect(screen.queryByText("Agent activity")).toBeNull();
    expect(screen.getByText(/^Estimated/)).toBeTruthy();
  });

  it("a_parked_job_with_a_summary_leads_with_it", () => {
    renderCard(
      makeJob({
        stage: "needs-human",
        park_summary: "Short",
        reason: "Long reason",
        park_resume: "",
      }),
    );
    expect(screen.getByText("Short")).toBeTruthy();
    expect(screen.getByText("Long reason")).toBeTruthy();
  });
});

describe("token bar", () => {
  it("the_token_bar_uses_the_running_total_when_higher", () => {
    const job = makeJob({
      token_view: { weighted: 900000, raw: 1, budget: 1000000, fraction: 0.9, live: true },
    });
    const { container } = render(<TokenBar job={job} />);
    expect(screen.getByText("900K of 1M tokens (90%, warn)")).toBeTruthy();
    const fill = container.querySelector("[data-fill]") as HTMLElement;
    expect(fill.style.width).toBe("90%");
  });

  it("a_full_budget_is_capped_and_marked_stop", () => {
    const job = makeJob({
      token_view: { weighted: 2000000, raw: 1, budget: 1000000, fraction: 2, live: false },
    });
    const { container } = render(<TokenBar job={job} />);
    expect(screen.getByText(/\(100%, stop\)/)).toBeTruthy();
    expect((container.querySelector("[data-fill]") as HTMLElement).style.width).toBe("100%");
  });

  it("no_token_view_shows_nothing", () => {
    const { container } = render(<TokenBar job={makeJob()} />);
    expect(container.firstChild).toBeNull();
  });
});

describe("review chips", () => {
  it("review_chips_show_each_state", () => {
    const reviews = {
      format: "pending",
      lint: "running",
      security: "pass",
      ux: "changes",
      ui: "skipped",
      code: "failed",
    };
    render(<ReviewChips job={makeJob({ reviews })} />);
    for (const [role, state] of Object.entries(reviews)) {
      expect(screen.getByText(`${role} ${state}`)).toBeTruthy();
    }
  });

  it("an_unknown_state_reads_as_pending", () => {
    render(<ReviewChips job={makeJob({ reviews: { lint: "odd" } })} />);
    expect(screen.getByText("lint pending")).toBeTruthy();
  });

  it("no_reviews_show_the_code_review", () => {
    render(<ReviewChips job={makeJob()} />);
    expect(screen.getByText("code pending")).toBeTruthy();
  });
});

describe("copy chip", () => {
  it("a_click_copies_the_command", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    render(<CopyChip command="factory cancel 001" />);
    fireEvent.click(screen.getByRole("button", { name: "factory cancel 001" }));
    expect(writeText).toHaveBeenCalledWith("factory cancel 001");
  });

  it("an_empty_command_has_no_chip", () => {
    const { container } = render(<CopyChip command="" />);
    expect(container.firstChild).toBeNull();
  });
});
