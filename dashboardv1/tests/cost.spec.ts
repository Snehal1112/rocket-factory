import { describe, expect, it } from "vitest";
import { costsSchema, jobSchema } from "@/api/schemas";
import type { Job } from "@/api/types";
import { costRow, estimateLine, groupNames, roleBar, trendRows } from "@/lib/cost";

function makeJob(overrides: Record<string, unknown> = {}): Job {
  return jobSchema.parse({ id: "001", stage: "build", ...overrides });
}

const EST = { group: "small", median: 280000, low: 220000, high: 370000, n: 4, n_approx: 0 };

describe("estimateLine", () => {
  it("shows the range, group and caveats for an unmerged card", () => {
    const job = makeJob({ estimate: { ...EST, n_approx: 4 } });
    expect(estimateLine(job)).toBe(
      "Estimated 220K to 370K weighted (small, 4 jobs, 4 approximate)",
    );
    const few = makeJob({
      stage: "spec",
      estimate: { group: "all", median: 10, low: 10, high: 10, n: 1, n_approx: 0 },
    });
    expect(estimateLine(few)).toContain("Estimated 10 to 10 weighted (all sizes, 1 job, few jobs)");
  });

  it("shows nothing without an estimate", () => {
    expect(estimateLine(makeJob())).toBe("");
    expect(estimateLine(makeJob({ estimate: "lots" }))).toBe("");
    expect(estimateLine(undefined)).toBe("");
  });

  it("compares the actual cost of a merged card with the range", () => {
    const merged = (weighted: number) =>
      estimateLine(makeJob({ stage: "merged", estimate: EST, token_view: { weighted } }));
    expect(merged(300000)).toBe("Cost 300K, estimate 220K to 370K: within the range");
    expect(merged(220000)).toContain("within the range");
    expect(merged(370000)).toContain("within the range");
    expect(merged(370001)).toContain("above the range");
    expect(merged(100)).toContain("below the range");
    const noActual = estimateLine(makeJob({ stage: "merged", estimate: EST }));
    expect(noActual).toContain("Estimated 220K to 370K");
    expect(noActual).not.toContain("Cost ");
  });
});

describe("roleBar", () => {
  it("has a segment per known role with its class", () => {
    const bar = roleBar({ builder: 62, committer: 20, reviewer: 10, message: 8 });
    expect(bar.map((s) => s.className)).toEqual([
      "role-builder",
      "role-committer",
      "role-reviewer",
      "role-message",
    ]);
    expect(bar[0]).toEqual({ role: "builder", pct: 62, className: "role-builder" });
  });

  it("gives an unknown role no class from file text", () => {
    const bar = roleBar({ "<img onerror=x>": 40, builder: 60 });
    expect(bar[0]).toEqual({ role: "<img onerror=x>", pct: 40, className: "role-other" });
    expect(roleBar({})).toEqual([]);
    expect(roleBar(null)).toEqual([]);
  });

  it("rounds and clamps shares and skips a non-finite one", () => {
    const bar = roleBar({ builder: 33.4, reviewer: Number.POSITIVE_INFINITY, committer: 250 });
    expect(bar.map((s) => [s.role, s.pct])).toEqual([
      ["builder", 33],
      ["committer", 100],
    ]);
  });
});

const COSTS = costsSchema.parse({
  generated_at: 100,
  groups: {
    small: { n: 4, n_approx: 4, median: 280000, low: 220000, high: 370000, roles: { builder: 62 } },
    medium: { n: 2, n_approx: 1, median: 300000, low: 250000, high: 350000 },
    all: { n: 6, n_approx: 5, median: 290000, low: 220000, high: 370000 },
  },
});

describe("costRow", () => {
  it("lists median, range and notes", () => {
    expect(costRow("small", COSTS.groups.small)).toEqual({
      name: "small",
      n: 4,
      median: "280K",
      range: "220K to 370K",
      notes: "4 of 4 approximate",
      approx: true,
    });
    const medium = costRow("medium", COSTS.groups.medium);
    expect(medium.notes).toBe("few jobs, 1 of 2 approximate");
  });

  it("lists groups in order with unknown ones last", () => {
    expect(groupNames({ zzz: 1, all: 1, small: 1, medium: 1 })).toEqual([
      "small",
      "medium",
      "all",
      "zzz",
    ]);
  });

  it("a group named like an object property is plain text", () => {
    const costs = costsSchema.parse(
      JSON.parse('{"groups":{"constructor":{"n":1,"n_approx":0,"median":5,"low":5,"high":5}}}'),
    );
    expect(groupNames(costs.groups)).toEqual(["constructor"]);
    const [name, group] = Object.entries(costs.groups)[0] ?? [];
    expect(name).toBe("constructor");
    expect(group && costRow(name, group).median).toBe("5");
  });
});

const NO_FIGURES = { n_approx: 0 };
const SMALL = {
  verdict: "fell",
  change_pct: -38,
  before: {
    n: 6,
    n_approx: 1,
    per_line: { n: 6, median: 1223, low: 900, high: 1500 },
    median_turns: 21,
    resumed_pct: 40,
    rework_pct: 17,
    park_pct: 33,
  },
  after: {
    n: 5,
    n_approx: 0,
    per_line: { n: 5, median: 760, low: 700, high: 800 },
    median_turns: 14,
    resumed_pct: 55,
    rework_pct: 0,
    park_pct: 20,
  },
};
const MEDIUM = {
  verdict: "not-enough-data",
  change_pct: null,
  before: { n: 2, ...NO_FIGURES },
  after: { n: 4, ...NO_FIGURES },
};

function groups(raw: Record<string, unknown>) {
  const parsed = costsSchema.parse({
    trend: { markers: [{ names: ["m"], cut: "002", groups: raw }] },
  });
  return Object.entries(parsed.trend?.markers[0]?.groups ?? {});
}

describe("trendRows", () => {
  it("draws a table row and two bars for a group with figures", () => {
    const { table, chart } = trendRows("carry-cap", groups({ small: SMALL }));
    expect(table[0]).toMatchObject({
      name: "small",
      kind: "figures",
      before: "1223 tokens per line",
      after: "760 tokens per line",
      change: "-38%",
      verdict: "fell",
      verdictClass: "trend-verdict-fell",
      turns: "21 -> 14",
      resumed: "40% -> 55%",
      rework: "17% -> 0%",
      parked: "33% -> 20%",
    });
    expect(chart?.title).toBe("Tokens per changed line before and after carry-cap");
    expect(chart?.rows[0]?.bars.map((b) => b.label)).toEqual([
      "small before: 1223 tokens per line",
      "small after: 760 tokens per line",
    ]);
    expect(chart?.rows[0]?.bars[0]?.width).toBe(200);
  });

  it("shows not enough data and draws no bars for that group", () => {
    const { table, chart } = trendRows("m", groups({ medium: MEDIUM }));
    expect(table[0]).toEqual({
      name: "medium",
      kind: "no-data",
      text: "not enough data (2 before, 4 after)",
    });
    expect(chart).toBeNull();
  });

  it("draws no bars when both medians are zero", () => {
    const side = { n: 3, n_approx: 0, per_line: { n: 3, median: 0, low: 0, high: 0 } };
    const flat = { verdict: "flat", change_pct: 0, before: side, after: side };
    const { table, chart } = trendRows("m", groups({ small: flat }));
    expect(chart?.rows[0]?.bars).toEqual([]);
    expect(JSON.stringify(table)).not.toContain("NaN");
  });

  it("shows a dash for a missing figure and no colour for an odd verdict", () => {
    const odd = { verdict: "weird", before: { n: 1, n_approx: 0 }, after: { n: 1, n_approx: 0 } };
    const row = trendRows("m", groups({ small: odd })).table[0];
    expect(row).toMatchObject({ before: "-", change: "-", turns: "- -> -", verdictClass: "" });
  });
});
