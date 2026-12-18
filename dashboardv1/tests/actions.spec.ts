import { describe, expect, it } from "vitest";
import { jobSchema } from "@/api/schemas";
import type { Job } from "@/api/types";
import {
  approveBlocked,
  approveCommand,
  type BodyError,
  buildCancelBody,
  buildCreateBody,
  buildOverrideBody,
  buildReworkBody,
  buildWaiveBody,
  cancelTitle,
  canRetry,
  changesNotice,
  checksFailed,
  dialogBody,
  dialogView,
  jobActions,
  jobPathFor,
  nothingToMerge,
  openChanges,
  overrideWarning,
  retryApprove,
  retryRework,
  reviewMissing,
} from "@/lib/actions";

function makeJob(overrides: Record<string, unknown> = {}): Job {
  return jobSchema.parse({ id: "001", stage: "build", ...overrides });
}

const FORM = {
  spec: "/a/spec.md",
  plans: "/a/plans",
  model: "",
  slug: "",
  run: true,
  series: true,
};
const SHA = "a".repeat(40);
const STUCK = makeJob({
  id: "007",
  stage: "needs-human",
  park_kind: "checks-failed",
  reason: "checks failed",
  reviews: {},
});

describe("buildCreateBody", () => {
  it("returns the body with run and series", () => {
    expect(buildCreateBody(FORM)).toEqual({
      spec: "/a/spec.md",
      plans: "/a/plans",
      run: true,
      series: true,
    });
  });

  it("adds one_job only when checked", () => {
    expect(buildCreateBody({ ...FORM, oneJob: true })).toEqual({
      spec: "/a/spec.md",
      plans: "/a/plans",
      run: true,
      series: true,
      one_job: true,
    });
    expect("one_job" in buildCreateBody({ ...FORM, oneJob: false })).toBe(false);
  });

  it("keeps model and slug only when given", () => {
    const body = buildCreateBody({
      ...FORM,
      model: " sonnet ",
      slug: "my-job",
      run: false,
      series: false,
    });
    expect(body).toEqual({
      spec: "/a/spec.md",
      plans: "/a/plans",
      model: "sonnet",
      slug: "my-job",
      run: false,
      series: false,
    });
  });

  it("refuses empty fields and relative paths with a message", () => {
    const bads = [
      { spec: "" },
      { plans: "  " },
      { spec: "spec.md" },
      { plans: "./plans" },
      { spec: "/a/../b" },
      { model: "bad model" },
      { model: "x".repeat(65) },
      { slug: "Upper" },
      { slug: "-lead" },
      { slug: "a".repeat(65) },
    ];
    for (const bad of bads) {
      const result = buildCreateBody({ ...FORM, ...bad });
      expect(result, JSON.stringify(bad)).toHaveProperty("error");
      expect(String((result as BodyError).error).length).toBeGreaterThan(0);
      expect("spec" in result).toBe(false);
    }
  });
});

describe("jobActions", () => {
  it("follows the stage and the cancelled flag", () => {
    const acts = (o: Record<string, unknown>) => jobActions(makeJob(o));
    expect(acts({ stage: "needs-human" })).toEqual(["approve", "rework", "cancel"]);
    expect(acts({ stage: "approve" })).toEqual(["approve", "cancel"]);
    expect(acts({ stage: "build" })).toEqual(["cancel"]);
    expect(acts({ stage: "merged" })).toEqual([]);
    expect(acts({ stage: "needs-human", cancelled: true })).toEqual([]);
    expect(acts({ stage: "needs-human", park_resume: "review" })).toEqual([
      "retry",
      "approve",
      "cancel",
    ]);
    const build = { stage: "needs-human", park_resume: "build" };
    expect(acts({ ...build, park_kind: "series-waiting" })).toEqual(["retry", "cancel"]);
    for (const kind of ["machine-waiting", "builder-stopped", "setup-failed"]) {
      expect(acts({ ...build, park_kind: kind })).toEqual(["retry", "rework", "cancel"]);
    }
    expect(acts({ stage: "needs-human", park_resume: "" })).toEqual([
      "approve",
      "rework",
      "cancel",
    ]);
    expect(acts({ stage: "needs-human", park_resume: 5 })).toEqual(["approve", "rework", "cancel"]);
    expect(acts({ stage: "needs-human", park_resume: "sync", cancelled: true })).toEqual([]);
  });

  it("offers rework on a checks-failed park with a resume", () => {
    const job = makeJob({
      stage: "needs-human",
      park_resume: "rereview",
      park_kind: "checks-failed",
    });
    expect(jobActions(job)).toContain("rework");
    const other = makeJob({
      stage: "needs-human",
      park_resume: "rereview",
      park_kind: "review-failed",
    });
    expect(jobActions(other)).toEqual(["retry", "approve", "cancel"]);
  });

  it("drops approve while open changes wait on a missing review", () => {
    const blocked = {
      stage: "needs-human",
      last_review: { verdict: "changes", blockers: 3 },
      reviews: { code: "changes", security: "failed" },
    };
    expect(approveBlocked(makeJob(blocked))).toBe(true);
    expect(jobActions(makeJob(blocked))).toEqual(["rework", "cancel"]);
    expect(jobActions(makeJob({ ...blocked, park_resume: "review" }))).toEqual(["retry", "cancel"]);
    expect(jobActions(makeJob({ ...blocked, stage: "approve" }))).toEqual(["cancel"]);
    const passed = { ...blocked, reviews: { code: "changes", security: "pass" } };
    expect(approveBlocked(makeJob(passed))).toBe(false);
    expect(jobActions(makeJob(passed))).toEqual(["approve", "rework", "cancel"]);
    expect(jobActions(makeJob({ ...passed, park_resume: "review" }))).toEqual([
      "retry",
      "approve",
      "cancel",
    ]);
  });

  it("offers approve for failed checks only", () => {
    const failed = { stage: "needs-human", park_resume: "rereview", park_kind: "checks-failed" };
    expect(jobActions(makeJob(failed))).toEqual(["retry", "approve", "rework", "cancel"]);
    expect(jobActions(makeJob({ ...failed, park_resume: "" }))).toContain("approve");
    const open = {
      ...failed,
      last_review: { verdict: "changes", blockers: 1 },
      reviews: { code: "pending" },
    };
    expect(jobActions(makeJob(open))).toContain("approve");
    for (const kind of ["setup-failed", "builder-tampered"]) {
      for (const park_resume of ["build", ""]) {
        const job = makeJob({ stage: "needs-human", park_resume, park_kind: kind });
        expect(jobActions(job)).not.toContain("approve");
      }
    }
  });
});

describe("jobPathFor", () => {
  it("builds the path from the button's own project", () => {
    expect(jobPathFor("p", "001", "retry")).toBe("api/projects/p/jobs/001/retry");
    expect(jobPathFor("alpha", "003", "approve")).toBe("api/projects/alpha/jobs/003/approve");
    expect(jobPathFor("beta", "003", "cancel")).toBe("api/projects/beta/jobs/003/cancel");
    expect(jobPathFor("alpha", "003", "rework")).not.toBe(jobPathFor("beta", "003", "rework"));
  });

  it("refuses unsafe parts", () => {
    const bads: [string | null, string, string][] = [
      ["", "1", "approve"],
      ["..", "1", "approve"],
      ["a/b", "1", "approve"],
      ["a", "x", "approve"],
      ["a", "1", "delete"],
      [null, "1", "approve"],
      ["a", "../1", "approve"],
    ];
    for (const [project, id, action] of bads) {
      expect(jobPathFor(project, id, action), JSON.stringify([project, id, action])).toBeNull();
    }
  });

  it("retry_maps_to_a_write_path", () => {
    expect(jobPathFor("p", "001", "retry")).toBe("api/projects/p/jobs/001/retry");
    expect(jobPathFor("p", "001", "retry!")).toBeNull();
  });
});

describe("body builders", () => {
  it("buildNoteBody needs a note for rework and trims it", () => {
    expect(buildReworkBody(" fix it ")).toEqual({ note: "fix it" });
    expect(buildReworkBody("")).toHaveProperty("error");
    expect(buildReworkBody("a\nb")).toHaveProperty("error");
    expect(buildReworkBody("x".repeat(201))).toHaveProperty("error");
  });

  it("buildWaiveBody refuses empty and multi-line reasons", () => {
    expect(buildWaiveBody(" known flake ")).toEqual({ waive_reason: "known flake" });
    expect(buildWaiveBody("")).toHaveProperty("error");
    expect(buildWaiveBody("a\nb")).toHaveProperty("error");
    expect(buildWaiveBody("x".repeat(201))).toHaveProperty("error");
  });

  it("buildCancelBody keeps reason and force only when set", () => {
    expect(buildCancelBody("", false)).toEqual({});
    expect(buildCancelBody(" why ", true)).toEqual({ reason: "why", force: true });
  });

  it("buildOverrideBody sends one reason", () => {
    expect(buildOverrideBody(" flaky ", false)).toEqual({ override_reason: "flaky" });
    expect(buildOverrideBody(" flaky ", true)).toEqual({
      override_reason: "flaky",
      waive_reason: "flaky",
    });
    expect(buildOverrideBody("  ", false)).toEqual({
      error: "Enter a reason to approve this job.",
    });
    expect(buildOverrideBody("a\nb", false)).toHaveProperty("error");
    expect(buildOverrideBody("x".repeat(201), false)).toHaveProperty("error");
  });
});

describe("cancelTitle", () => {
  it("names the later plans of a series", () => {
    expect(cancelTitle(makeJob({ id: "030" }))).toBe("Cancel job 030");
    const series = (s: Record<string, unknown>, id = "030") => makeJob({ id, series: s });
    expect(cancelTitle(series({ id: "S7", index: 1, total: 5 }))).toBe(
      "Cancel job 030 and the later plans of S7",
    );
    expect(cancelTitle(series({ id: "S7", index: 5, total: 5 }, "034"))).toBe("Cancel job 034");
    expect(cancelTitle(series({ index: 1, total: 2 }, "040"))).toBe("Cancel job 040");
  });
});

describe("overrideWarning", () => {
  it("says what was not reviewed", () => {
    const base = {
      stage: "needs-human",
      park_kind: "checks-failed",
      reason: "checks failed: cargo test",
      reviews: { code: "pass" },
    };
    expect(overrideWarning(makeJob(base))).toBe("checks failed: cargo test.");
    const open = {
      ...base,
      reviews: { code: "pending" },
      last_review: { verdict: "changes", blockers: 2 },
    };
    const text = overrideWarning(makeJob(open));
    expect(text.startsWith("checks failed: cargo test.")).toBe(true);
    expect(text).toContain("The last fix was not reviewed.");
    expect(text).toContain("2 review blockers are still open.");
    const one = makeJob({ ...open, last_review: { verdict: "changes", blockers: 1 } });
    expect(overrideWarning(one)).toContain("1 review blocker is still open.");
  });

  it("ends the reason with one mark", () => {
    const job = (reason: string) =>
      makeJob({ stage: "needs-human", park_kind: "checks-failed", reason, reviews: {} });
    expect(overrideWarning(job("checks failed"))).toBe("checks failed.");
    for (const reason of ["done.", "what!", "why?", "failed:"]) {
      expect(overrideWarning(job(reason))).toBe(reason);
    }
  });
});

describe("dialogView", () => {
  it("shows force on cancel only", () => {
    const job = makeJob({ id: "007", stage: "needs-human" });
    for (const action of ["rework", "waive", "override"]) {
      expect(dialogView(action, "007", job)?.force, action).toBe(false);
    }
    expect(dialogView("cancel", "007", job)?.force).toBe(true);
    expect(dialogView("approve", "007", job)).toBeNull();
  });

  it("names the action", () => {
    const view = (action: string) => {
      const v = dialogView(action, "007", STUCK);
      return { title: v?.title, label: v?.label, submit: v?.submit };
    };
    expect(view("rework")).toEqual({
      title: "Rework job 007",
      label: "Note for the builder ",
      submit: "Confirm",
    });
    expect(view("cancel")).toEqual({
      title: "Cancel job 007",
      label: "Reason (optional) ",
      submit: "Confirm",
    });
    expect(view("waive")).toEqual({
      title: "Approve job 007 with open blockers",
      label: "Why merge with open blockers? ",
      submit: "Confirm",
    });
    expect(view("override")).toEqual({
      title: "Approve job 007 with failed checks",
      label: "Why merge with failed checks? ",
      submit: "Approve anyway",
    });
    const series = makeJob({ id: "007", series: { id: "s1", index: 1, total: 2 } });
    expect(dialogView("cancel", "007", series)?.title).toBe(
      "Cancel job 007 and the later plans of s1",
    );
  });

  it("warns on an override only", () => {
    expect(dialogView("override", "007", STUCK)?.warning).toBe(overrideWarning(STUCK));
    for (const action of ["rework", "cancel", "waive"]) {
      expect(dialogView(action, "007", STUCK)?.warning, action).toBe("");
    }
  });

  it("works without a job", () => {
    expect(dialogView("cancel", "007", undefined)?.title).toBe("Cancel job 007");
    expect(dialogView("override", "007", undefined)?.warning).toBe("");
  });
});

describe("dialogBody", () => {
  it("sends the commit the dialog opened with", () => {
    expect(dialogBody("approve", { head: SHA })).toEqual({ head: SHA });
    expect(dialogBody("waive", { note: "ok", head: SHA })).toEqual({
      waive_reason: "ok",
      head: SHA,
    });
    expect(dialogBody("override", { note: "ok", blockers: true, head: SHA })).toEqual({
      override_reason: "ok",
      waive_reason: "ok",
      head: SHA,
    });
    expect(dialogBody("override", { note: "ok", blockers: false, head: SHA })).toEqual({
      override_reason: "ok",
      head: SHA,
    });
  });

  it("an approve without a commit sends no head", () => {
    for (const action of ["approve", "waive", "override"]) {
      for (const head of [undefined, null, ""]) {
        expect(dialogBody(action, { note: "ok", head }), `${action} ${head}`).not.toHaveProperty(
          "head",
        );
      }
    }
  });

  it("rework and cancel never send a head", () => {
    expect(dialogBody("rework", { note: "fix it", head: SHA })).toEqual({ note: "fix it" });
    expect(dialogBody("cancel", { note: "old", force: true, head: SHA })).toEqual({
      reason: "old",
      force: true,
    });
  });

  it("passes an error on", () => {
    const same: [string, { error: string }][] = [
      ["waive", buildWaiveBody("") as { error: string }],
      ["override", buildOverrideBody("", false) as { error: string }],
      ["rework", buildReworkBody("") as { error: string }],
    ];
    for (const [action, expected] of same) {
      const body = dialogBody(action, { note: "", head: SHA });
      expect(body, action).toHaveProperty("error", expected.error);
      expect(body, action).not.toHaveProperty("head");
    }
  });

  it("approve_never_sends_without_review", () => {
    const body = dialogBody("approve", { head: SHA });
    expect(body).not.toHaveProperty("without_review");
    expect(body).toHaveProperty("head", SHA);
    expect(dialogBody("approve", {})).toEqual({});
  });
});

describe("approve rules", () => {
  it("approveCommand offers nothing while open changes wait on a missing review", () => {
    const blocked = {
      stage: "needs-human",
      last_review: { verdict: "changes", blockers: 3 },
      reviews: { code: "changes", security: "failed" },
    };
    const job = makeJob(blocked);
    expect(approveBlocked(job)).toBe(true);
    expect(approveCommand(job)).toBe("");
    const passed = makeJob({ ...blocked, reviews: { code: "changes", security: "pass" } });
    expect(approveBlocked(passed)).toBe(false);
    expect(approveCommand(passed)).toContain("--waive");
  });

  it("approveCommand asks for the flag a missing review needs", () => {
    const pending = makeJob({ id: "003", stage: "needs-human", reviews: { code: "pending" } });
    expect(approveCommand(pending)).toBe("factory approve 003 --without-review");
    const passed = makeJob({ id: "003", stage: "needs-human", reviews: { code: "pass" } });
    expect(approveCommand(passed)).toBe("factory approve 003");
    const open = makeJob({
      id: "003",
      stage: "needs-human",
      reviews: { code: "changes" },
      last_review: { round: 2, verdict: "changes", blockers: 3, file: "review-2.md" },
    });
    expect(approveCommand(open)).toBe('factory approve 003 --waive "<reason>"');
  });

  it("openChanges is true only for a changes verdict", () => {
    const last = (verdict: string) => makeJob({ last_review: { verdict, blockers: 1 } });
    expect(openChanges(last("changes"))).toBe(true);
    expect(openChanges(last("approve"))).toBe(false);
    expect(openChanges(makeJob())).toBe(false);
  });

  it("changesNotice counts the blockers", () => {
    const notice = (blockers: number) =>
      changesNotice(makeJob({ last_review: { verdict: "changes", blockers } }));
    expect(notice(3)).toBe("The review asked for changes (3 blockers).");
    expect(notice(1)).toBe("The review asked for changes (1 blocker).");
  });

  it("reviewMissing counts code and security reviews", () => {
    expect(reviewMissing(makeJob({ reviews: {} }))).toBe(true);
    expect(reviewMissing(makeJob({ reviews: { code: "pass" } }))).toBe(false);
    expect(reviewMissing(makeJob({ reviews: { code: "skipped" } }))).toBe(false);
    expect(reviewMissing(makeJob({ reviews: { code: "running" } }))).toBe(true);
    expect(reviewMissing(makeJob({ reviews: { code: "pass", security: "failed" } }))).toBe(true);
    expect(reviewMissing(makeJob({ reviews: { code: "pass", ux: "pending" } }))).toBe(false);
  });

  const FAILED = {
    stage: "needs-human",
    park_kind: "checks-failed",
    park_resume: "rereview",
    reason: "checks failed: cargo test",
  };

  it("a failed-checks job offers approve anyway", () => {
    const job = makeJob({ ...FAILED, reviews: { code: "pass" } });
    expect(checksFailed(job)).toBe(true);
    expect(checksFailed(makeJob({ stage: "build", park_kind: "checks-failed" }))).toBe(false);
    expect(approveCommand(job)).toBe('factory approve 001 --override "<reason>"');
  });

  it("open blockers add the waiver to the command", () => {
    const job = makeJob({
      ...FAILED,
      last_review: { round: 2, verdict: "changes", blockers: 2, file: "review-2.md" },
      reviews: { code: "pending", security: "pending" },
    });
    expect(approveBlocked(job)).toBe(false);
    expect(approveCommand(job)).toBe(
      'factory approve 001 --override "<reason>" --waive "<reason>"',
    );
  });

  it("failed setup and tampering offer no approve", () => {
    for (const kind of ["setup-failed", "builder-tampered"]) {
      for (const park_resume of ["build", ""]) {
        const job = makeJob({ stage: "needs-human", park_kind: kind, park_resume });
        expect(nothingToMerge(job)).toBe(true);
        expect(approveCommand(job)).toBe("");
      }
    }
    expect(nothingToMerge(makeJob({ park_kind: "checks-failed" }))).toBe(false);
  });
});

describe("retry chips", () => {
  it("canRetry needs a resume point and no cancel", () => {
    expect(canRetry(makeJob({ park_resume: "review" }))).toBe(true);
    expect(canRetry(makeJob({ park_resume: "review", cancelled: true }))).toBe(false);
    expect(canRetry(makeJob({ park_resume: "" }))).toBe(false);
    expect(canRetry(makeJob())).toBe(false);
  });

  it("retryApprove hides at build except for failed checks", () => {
    const base = { stage: "needs-human", reviews: { code: "pass" } };
    expect(retryApprove(makeJob({ ...base, park_resume: "build" }))).toBe("");
    expect(retryApprove(makeJob({ ...base, park_resume: "review" }))).toBe("factory approve 001");
    const failed = makeJob({ ...base, park_resume: "build", park_kind: "checks-failed" });
    expect(retryApprove(failed)).toContain("--override");
  });

  it("retryRework follows the park kind", () => {
    const rework = (o: Record<string, unknown>) => retryRework(makeJob(o));
    const chip = "factory rework 001 <note>";
    expect(rework({ park_resume: "build" })).toBe(chip);
    expect(rework({ park_resume: "build", park_kind: "series-waiting" })).toBe("");
    for (const kind of ["machine-waiting", "builder-stopped", "checks-failed", "setup-failed"]) {
      expect(rework({ park_resume: "review", park_kind: kind }), kind).toBe(chip);
    }
    expect(rework({ park_resume: "review", park_kind: "review-failed" })).toBe("");
  });
});
