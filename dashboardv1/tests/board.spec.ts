import { describe, expect, it } from "vitest";
import { draftCardSchema, jobSchema, specCardSchema } from "@/api/schemas";
import type { DraftCard, Job, SpecCard } from "@/api/types";
import {
  groupByStage,
  MERGED_LIMIT,
  providerLabel,
  reviewRoles,
  roundPips,
  STAGES,
  taskStatus,
} from "@/lib/board";

function makeJob(overrides: Record<string, unknown> = {}): Job {
  return jobSchema.parse({ id: "001", stage: "build", stage_since: 100, ...overrides });
}

function makeSpec(overrides: Record<string, unknown> = {}): SpecCard {
  return specCardSchema.parse({ series_id: "S2", stage: "spec", ...overrides });
}

function makeDraft(overrides: Record<string, unknown> = {}): DraftCard {
  return draftCardSchema.parse({ slug: "dark-mode", stage: "interviewing", ...overrides });
}

function column(columns: ReturnType<typeof groupByStage>, key: string) {
  const found = columns.find((c) => c.key === key);
  if (!found) throw new Error(`no column ${key}`);
  return found;
}

function ids(columns: ReturnType<typeof groupByStage>, key: string): string[] {
  return column(columns, key).cards.map((card) =>
    card.kind === "job" ? `job:${card.job.id}` : `spec:${card.spec.series_id}`,
  );
}

describe("groupByStage", () => {
  it("has the six stage columns in order with counts", () => {
    const jobs = [
      makeJob({ stage: "build" }),
      makeJob({ id: "002", stage: "build" }),
      makeJob({ id: "003", stage: "spec" }),
    ];
    const columns = groupByStage(jobs, [], []);
    expect(columns.map((c) => c.title)).toEqual([
      "Spec",
      "Build",
      "Review",
      "Approve",
      "Merged",
      "Needs human",
    ]);
    expect(column(columns, "build").count).toBe(2);
    expect(column(columns, "review").cards).toEqual([]);
    expect(columns.map((c) => c.key)).toEqual(STAGES.map((s) => s.key));
  });

  it("a merged spec card sorts among the merged jobs by time", () => {
    const jobs = [
      makeJob({ id: "001", stage: "merged", stage_since: 100 }),
      makeJob({ id: "002", stage: "merged", stage_since: 300 }),
    ];
    const specs = [makeSpec({ series_id: "S9", stage: "merged", stage_since: 200 })];
    expect(ids(groupByStage(jobs, specs, []), "merged")).toEqual(["job:002", "spec:S9", "job:001"]);
  });

  it("the merged column keeps the 10 newest cards of any kind and counts all", () => {
    const jobs = Array.from({ length: 8 }, (_, n) =>
      makeJob({ id: String(n + 1).padStart(3, "0"), stage: "merged", stage_since: n + 1 }),
    );
    const specs = Array.from({ length: 5 }, (_, n) =>
      makeSpec({ series_id: `S${n + 1}`, stage: "merged", stage_since: n + 9 }),
    );
    const merged = column(groupByStage(jobs, specs, []), "merged");
    expect(MERGED_LIMIT).toBe(10);
    expect(merged.cards).toHaveLength(10);
    expect(merged.count).toBe(13);
    const order = ids(groupByStage(jobs, specs, []), "merged");
    expect(order.indexOf("spec:S5")).toBeLessThan(order.indexOf("spec:S4"));
    expect(order).not.toContain("job:001");
  });

  it("columns other than merged are not capped", () => {
    const jobs = Array.from({ length: 12 }, (_, n) =>
      makeJob({ id: String(n + 1).padStart(3, "0"), stage_since: n + 1 }),
    );
    expect(column(groupByStage(jobs, [], []), "build").cards).toHaveLength(12);
  });

  it("equal times keep the later entry first", () => {
    const jobs = [makeJob({ id: "001", stage_since: 50 }), makeJob({ id: "002", stage_since: 50 })];
    expect(ids(groupByStage(jobs, [], []), "build")).toEqual(["job:002", "job:001"]);
  });

  it("a job with no stage_since sorts last", () => {
    const jobs = [
      makeJob({ id: "001", stage_since: undefined }),
      makeJob({ id: "002", stage_since: 50 }),
    ];
    expect(ids(groupByStage(jobs, [], []), "build")).toEqual(["job:002", "job:001"]);
  });

  it("a non-numeric stage_since counts as 0", () => {
    const jobs = [
      makeJob({ id: "001", stage_since: "99" }),
      makeJob({ id: "002", stage_since: 5 }),
    ];
    expect(ids(groupByStage(jobs, [], []), "build")).toEqual(["job:002", "job:001"]);
  });

  it("every column sorts specs and jobs together", () => {
    const jobs = [makeJob({ id: "001", stage: "needs-human", stage_since: 10 })];
    const specs = [makeSpec({ series_id: "S7", stage: "needs-human", stage_since: 20 })];
    expect(ids(groupByStage(jobs, specs, []), "needs-human")).toEqual(["spec:S7", "job:001"]);
  });

  it("drafts stay first in the spec column and are counted", () => {
    const jobs = [makeJob({ id: "001", stage: "spec", stage_since: 40 })];
    const specs = [makeSpec({ series_id: "S7", stage: "spec", stage_since: 50 })];
    const spec = column(groupByStage(jobs, specs, [makeDraft()]), "spec");
    expect(spec.drafts.map((d) => d.slug)).toEqual(["dark-mode"]);
    expect(spec.cards.map((c) => c.kind)).toEqual(["spec", "job"]);
    expect(spec.count).toBe(3);
  });

  it("an_unknown_stage_goes_to_the_stray_group", () => {
    const columns = groupByStage([makeJob({ id: "007", stage: "limbo" })], [], []);
    expect(columns).toHaveLength(STAGES.length + 1);
    const stray = column(columns, "unknown");
    expect(stray.count).toBe(1);
    expect(ids(columns, "unknown")).toEqual(["job:007"]);
    expect(groupByStage([], [], []).some((c) => c.key === "unknown")).toBe(false);
  });
});

describe("reviewRoles", () => {
  it("shows only the roles the job has, in the usual order", () => {
    expect(reviewRoles(makeJob({ reviews: { code: "pass" } }))).toEqual(["code"]);
    const four = makeJob({
      reviews: { code: "pass", ui: "skipped", security: "pass", ux: "skipped" },
    });
    expect(reviewRoles(four)).toEqual(["security", "ux", "ui", "code"]);
  });

  it("shows the one review that will run for a job with no review state", () => {
    expect(reviewRoles(makeJob({ reviews: {} }))).toEqual(["code"]);
    expect(reviewRoles(undefined)).toEqual(["code"]);
  });
});

describe("providerLabel", () => {
  it("a card shows a provider chip only when provider is set", () => {
    expect(providerLabel(makeJob({ provider: "codex" }))).toBe("codex");
    expect(providerLabel(makeJob({}))).toBeNull();
  });

  it("the_provider_chip_keeps_its_text_as_plain_text", () => {
    expect(providerLabel(makeJob({ provider: "<img src=x>" }))).toBe("<img src=x>");
  });

  it("an_empty_provider_shows_no_chip", () => {
    expect(providerLabel(makeJob({ provider: "" }))).toBeNull();
    expect(providerLabel(undefined)).toBeNull();
  });
});

describe("taskStatus", () => {
  it("keeps a known status and treats the rest as pending", () => {
    expect(taskStatus({ status: "active" })).toBe("active");
    expect(taskStatus({ status: "done" })).toBe("done");
    expect(taskStatus({ status: "weird" })).toBe("pending");
    expect(taskStatus({})).toBe("pending");
  });
});

describe("roundPips", () => {
  it("follows the round", () => {
    expect(roundPips(3, 6)).toEqual([true, true, true]);
    expect(roundPips(0, 6)).toEqual([false, false]);
    expect(roundPips(9, 6)).toHaveLength(6);
    expect(roundPips(9, 6).every(Boolean)).toBe(true);
    expect(roundPips(Number.NaN, 6)).toEqual([false, false]);
  });
});
