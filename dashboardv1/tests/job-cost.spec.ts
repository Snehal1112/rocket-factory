import { describe, expect, it } from "vitest";
import type { JobCost } from "@/api/types";
import { costBars, costNotes, costTotal, formatUsd } from "@/lib/job-cost";

// role, round, model, [input, cache_write, cache_read, output] in tokens, the same in micro-dollars.
const RUNS = [
  ["builder", 1, "claude-sonnet-5-5", [52, 77989, 1621813, 21760], [104, 194973, 162181, 217600]],
  ["builder", 1, "claude-sonnet-5-5", [76, 57521, 4275573, 20977], [152, 143803, 427557, 209770]],
  ["builder", 1, "claude-sonnet-5-5", [34, 53531, 793646, 13809], [68, 133828, 79365, 138090]],
  ["reviewer", 1, "claude-opus-5-5", [20, 63900, 439086, 6636], [80, 319500, 87817, 132720]],
  ["security-review", 1, "claude-opus-5-5", [8, 49906, 106262, 4480], [32, 249530, 21252, 89600]],
  ["builder", 2, "claude-sonnet-5-5", [22, 20139, 733313, 5855], [44, 50348, 73331, 58550]],
  ["reviewer", 2, "claude-sonnet-5-5", [4, 23165, 14161, 1022], [8, 57913, 1416, 10220]],
  ["security-review", 2, "claude-sonnet-5-5", [4, 22855, 13851, 825], [8, 57138, 1385, 8250]],
] as const;

type Run = JobCost["runs"][number];
type Quad = readonly [number, number, number, number];

const split = ([input, cache_write, cache_read, output]: Quad) => ({
  input,
  cache_write,
  cache_read,
  output,
});

function run(role: string, round: number, model: string, tokens: Quad, micro: Quad): Run {
  return {
    role,
    round,
    provider: "claude",
    model,
    tokens: split(tokens),
    micro_usd: split(micro),
    approximate: false,
  };
}

function job144(): JobCost {
  return {
    runs: RUNS.map(([role, round, model, tokens, micro]) => run(role, round, model, tokens, micro)),
    total_micro_usd: 2926633,
    unpriced: 0,
    approximate: 0,
    skipped: 0,
  };
}

const unpricedRun: Run = {
  ...run("builder", 3, "gpt-x", [5, 6, 7, 8], [0, 0, 0, 0]),
  provider: "codex",
  micro_usd: null,
};

describe("job cost bars", () => {
  it("runs_are_bars_in_log_order", () => {
    const bars = costBars(job144(), "run");
    expect(bars).toHaveLength(8);
    expect(bars[0]?.label).toBe("1 R1 builder");
    expect(bars[0]?.text).toBe("$0.57");
    expect(bars[1]?.text).toBe("$0.78");
    expect(bars[4]?.label).toBe("5 R1 security");
    expect(bars[0]?.key).toBe("run-1");
    expect(new Set(bars.map((b) => b.key)).size).toBe(8);
    expect(bars[0]?.detail[0]).toBe("claude-sonnet-5-5");
    expect(bars[0]?.detail).toHaveLength(5);
    expect(bars[0]?.detail[1]).toBe("cache write 78K");
    expect(bars.map((b) => b.color).slice(0, 5)).toEqual([
      "var(--primary)",
      "var(--primary)",
      "var(--primary)",
      "var(--muted-foreground)",
      "var(--attention)",
    ]);
  });

  it("an empty role reads agent and takes the other colour", () => {
    const cost = job144();
    cost.runs = [run("", 1, "m", [1, 1, 1, 1], [1, 1, 1, 1])];
    const [bar] = costBars(cost, "run");
    expect(bar?.label).toBe("1 R1 agent");
    expect(bar?.color).toBe("var(--input)");
  });

  it("roles_add_up_with_their_share", () => {
    const bars = costBars(job144(), "role");
    expect(bars.map((b) => b.text)).toEqual(["$1.89 (65%)", "$0.61 (21%)", "$0.43 (15%)"]);
    expect(bars.map((b) => b.label)).toEqual(["builder", "reviewer", "security"]);
    expect(bars[0]?.detail[0]).toBe("4 runs");
    expect(bars[0]?.key).not.toBe(bars[1]?.key);
  });

  it("token_types_add_up_with_their_share", () => {
    const bars = costBars(job144(), "type");
    expect(bars.map((b) => b.label)).toEqual(["Cache write", "Cache read", "Output", "Input"]);
    expect(bars.map((b) => b.text)).toEqual([
      "$1.21 (41%)",
      "$0.85 (29%)",
      "$0.86 (30%)",
      "under $0.01 (0%)",
    ]);
    expect(bars[0]?.detail).toEqual(["cache write 369K"]);
    expect(bars.map((b) => b.color)).toEqual([
      "var(--primary)",
      "var(--muted-foreground)",
      "var(--attention)",
      "var(--input)",
    ]);
  });

  it("an_unpriced_run_makes_the_total_a_minimum", () => {
    const cost = job144();
    cost.runs = [...cost.runs, unpricedRun];
    cost.unpriced = 1;
    expect(costTotal(cost)).toBe("at least $2.93 estimated");
    const runs = costBars(cost, "run");
    expect(runs[8]?.text).toBe("no price");
    expect(runs[8]?.micro).toBeNull();
    const roles = costBars(cost, "role");
    expect(roles[0]?.text.startsWith("at least ")).toBe(true);
    expect(roles[1]?.text.startsWith("at least ")).toBe(false);
  });

  it("a_job_without_any_price_shows_no_total", () => {
    const cost: JobCost = {
      runs: [unpricedRun, { ...unpricedRun, role: "reviewer" }],
      total_micro_usd: 0,
      unpriced: 2,
      approximate: 0,
      skipped: 0,
    };
    expect(costTotal(cost)).toBe("No price for this job");
    expect(costBars(cost, "type")).toEqual([]);
    const roles = costBars(cost, "role");
    expect(roles.map((b) => b.text)).toEqual(["no price", "no price"]);
    expect(roles[0]?.micro).toBeNull();
  });

  it("a_tiny_cost_is_not_shown_as_zero", () => {
    expect(formatUsd(496)).toBe("under $0.01");
    expect(formatUsd(4999)).toBe("under $0.01");
    expect(formatUsd(5000)).toBe("$0.01");
    expect(formatUsd(0)).toBe("$0.00");
    expect(formatUsd(1234560000)).toBe("$1,234.56");
  });

  it("approximate_figures_are_marked", () => {
    const cost = job144();
    const first = cost.runs[0];
    if (!first) throw new Error("no run");
    cost.runs = [{ ...first, approximate: true }, ...cost.runs.slice(1)];
    cost.approximate = 1;
    expect(costBars(cost, "run")[0]?.text).toBe("~$0.57");
    expect(costNotes(cost, false)).toContain(
      "1 run is approximate, because the log lacks the exact model or output count.",
    );
  });

  it("notes_appear_only_when_they_apply", () => {
    const note = "An estimate from list prices, not a bill.";
    expect(costNotes(job144(), false)).toEqual([note]);
    const cost = { ...job144(), skipped: 1 };
    expect(costNotes(cost, true)).toEqual([
      note,
      "The agent that is running is not counted yet.",
      "1 log line could not be read.",
    ]);
    const many = { ...job144(), unpriced: 2, approximate: 3, skipped: 2 };
    expect(costNotes(many, false)).toEqual([
      note,
      "2 runs have no known price.",
      "3 runs are approximate, because the log lacks the exact model or output count.",
      "2 log lines could not be read.",
    ]);
    expect(costNotes({ ...job144(), unpriced: 1 }, false)[1]).toBe("1 run has no known price.");
  });
});
