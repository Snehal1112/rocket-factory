"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const projects = require("../static/projects.js");

const LIST = [
  { name: "zeta", status: "disabled", reason: "project.toml is broken" },
  { name: "alpha", status: "ready", reason: null },
  { name: "mid", status: "busy", reason: "a job is running" },
];

test("renderProjectTabs orders by name and marks the selected tab", () => {
  const html = projects.renderProjectTabs(LIST, "mid");
  const names = [...html.matchAll(/data-project="([^"]+)"/g)].map((m) => m[1]);
  assert.deepEqual(names, ["alpha", "mid", "zeta"]);
  assert.match(html, /data-project="mid"[^>]*aria-selected="true"/);
  assert.match(html, /data-project="alpha"[^>]*aria-selected="false"/);
});

test("renderProjectTabs marks a disabled project with its reason", () => {
  const html = projects.renderProjectTabs(LIST, "alpha");
  assert.match(html, /tab-disabled/);
  assert.match(html, /project\.toml is broken/);
  assert.equal((html.match(/tab-disabled/g) || []).length, 1);
});

test("renderProjectTabs escapes names and reasons", () => {
  const html = projects.renderProjectTabs([{ name: "a\"<b>", status: "disabled", reason: "<script>x</script>" }], null);
  assert.ok(!html.includes("<script>"));
  assert.ok(!html.includes("<b>"));
});

test("renderProjectTabs gives nothing for no projects", () => {
  assert.equal(projects.renderProjectTabs([], null), "");
  assert.equal(projects.renderProjectTabs(null, null), "");
});

test("the selected project survives a poll refresh", () => {
  assert.equal(projects.selectProject(LIST, "mid"), "mid");
  const refreshed = LIST.map((p) => ({ ...p }));
  assert.equal(projects.selectProject(refreshed, "mid"), "mid");
});

test("selectProject falls back to the first ready project by name", () => {
  assert.equal(projects.selectProject(LIST, null), "alpha");
  assert.equal(projects.selectProject(LIST, "gone"), "alpha");
  assert.equal(projects.selectProject([{ name: "b", status: "disabled" }, { name: "a", status: "disabled" }], null), "a");
  assert.equal(projects.selectProject([], "x"), null);
});

test("renderProjectNote explains a project that cannot take work", () => {
  assert.match(projects.renderProjectNote(LIST[0]), /project\.toml is broken/);
  assert.equal(projects.renderProjectNote(LIST[1]), "");
  assert.equal(projects.renderProjectNote(null), "");
});

const FORM = { spec: "/a/spec.md", plans: "/a/plans", model: "", slug: "", run: true, series: true };

test("buildCreateBody returns the body with run and series", () => {
  assert.deepEqual(projects.buildCreateBody(FORM), { spec: "/a/spec.md", plans: "/a/plans", run: true, series: true });
});

test("buildCreateBody adds one_job only when checked", () => {
  assert.deepEqual(projects.buildCreateBody({ ...FORM, oneJob: true }), {
    spec: "/a/spec.md",
    plans: "/a/plans",
    run: true,
    series: true,
    one_job: true,
  });
  assert.equal("one_job" in projects.buildCreateBody({ ...FORM, oneJob: false }), false);
});

test("buildCreateBody keeps model and slug only when given", () => {
  const body = projects.buildCreateBody({ ...FORM, model: " sonnet ", slug: "my-job", run: false, series: false });
  assert.deepEqual(body, { spec: "/a/spec.md", plans: "/a/plans", model: "sonnet", slug: "my-job", run: false, series: false });
});

test("buildCreateBody refuses empty fields and relative paths with a message", () => {
  for (const bad of [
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
  ]) {
    const result = projects.buildCreateBody({ ...FORM, ...bad });
    assert.equal(typeof result.error, "string", JSON.stringify(bad));
    assert.ok(result.error.length > 0);
    assert.equal(result.spec, undefined);
  }
});

test("isSafeId accepts digits only", () => {
  assert.equal(projects.isSafeId("001"), true);
  assert.equal(projects.isSafeId("12"), true);
  for (const bad of ["", "1a", "../1", "1/2", " 1", "1 ", null, undefined, 5]) {
    assert.equal(projects.isSafeId(bad), false, String(bad));
  }
});

test("jobActions follows the stage and the cancelled flag", () => {
  assert.deepEqual(projects.jobActions({ stage: "needs-human" }), ["approve", "rework", "cancel"]);
  assert.deepEqual(projects.jobActions({ stage: "approve" }), ["approve", "cancel"]);
  assert.deepEqual(projects.jobActions({ stage: "build" }), ["cancel"]);
  assert.deepEqual(projects.jobActions({ stage: "merged" }), []);
  assert.deepEqual(projects.jobActions({ stage: "needs-human", cancelled: true }), []);
  assert.deepEqual(projects.jobActions({ stage: "needs-human", park_resume: "review" }), ["retry", "approve", "cancel"]);
  assert.deepEqual(projects.jobActions({ stage: "needs-human", park_resume: "build", park_kind: "series-waiting" }), ["retry", "cancel"]);
  assert.deepEqual(projects.jobActions({ stage: "needs-human", park_resume: "build", park_kind: "machine-waiting" }), ["retry", "rework", "cancel"]);
  assert.deepEqual(projects.jobActions({ stage: "needs-human", park_resume: "build", park_kind: "builder-stopped" }), ["retry", "rework", "cancel"]);
  assert.deepEqual(projects.jobActions({ stage: "needs-human", park_resume: "build", park_kind: "setup-failed" }), ["retry", "rework", "cancel"]);
  assert.deepEqual(projects.jobActions({ stage: "needs-human", park_resume: "" }), ["approve", "rework", "cancel"]);
  assert.deepEqual(projects.jobActions({ stage: "needs-human", park_resume: 5 }), ["approve", "rework", "cancel"]);
  assert.deepEqual(projects.jobActions({ stage: "needs-human", park_resume: "sync", cancelled: true }), []);
});

test("jobActions offers rework on a checks-failed park with a resume", () => {
  const job = { stage: "needs-human", park_resume: "rereview", park_kind: "checks-failed" };
  assert.ok(projects.jobActions(job).includes("rework"));
  const other = { stage: "needs-human", park_resume: "rereview", park_kind: "review-failed" };
  assert.deepEqual(projects.jobActions(other), ["retry", "approve", "cancel"]);
});

test("a reply for a stale project is dropped", () => {
  assert.equal(projects.acceptReply("alpha", "alpha"), true);
  assert.equal(projects.acceptReply("alpha", "beta"), false);
  assert.equal(projects.acceptReply(null, null), true);
  assert.equal(projects.acceptReply("alpha", null), false);
});

test("jobPathFor builds the path from the button's own project", () => {
  assert.equal(projects.jobPathFor("p", "001", "retry"), "api/projects/p/jobs/001/retry");
  assert.equal(projects.jobPathFor("alpha", "003", "approve"), "api/projects/alpha/jobs/003/approve");
  assert.equal(projects.jobPathFor("beta", "003", "cancel"), "api/projects/beta/jobs/003/cancel");
  // A job id of project alpha is never built against another project: the project argument decides.
  assert.notEqual(projects.jobPathFor("alpha", "003", "rework"), projects.jobPathFor("beta", "003", "rework"));
});

test("jobPathFor refuses unsafe parts", () => {
  for (const args of [["", "1", "approve"], ["..", "1", "approve"], ["a/b", "1", "approve"], ["a", "x", "approve"], ["a", "1", "delete"], [null, "1", "approve"], ["a", "../1", "approve"]]) {
    assert.equal(projects.jobPathFor(...args), null, JSON.stringify(args));
  }
});

test("action buttons carry their project", () => {
  const board = require("../static/board.js");
  const html = board.actionButtons({ id: "003", project: "alpha", actions: ["approve", "cancel"] });
  assert.equal((html.match(/data-act-project="alpha"/g) || []).length, 2);
});

test("errorText shows the stable code and the message", () => {
  assert.equal(projects.errorText({ error: { code: "conflict", message: "busy" } }, 409), "conflict: busy");
  assert.equal(projects.errorText({ error: { code: "token_rejected", message: "m" } }, 502), "token_rejected: m");
  assert.equal(projects.errorText(null, 500), "HTTP 500");
  assert.equal(projects.errorText({ nope: 1 }, 400), "HTTP 400");
});

test("buildNoteBody needs a note for rework and trims it", () => {
  assert.deepEqual(projects.buildReworkBody(" fix it "), { note: "fix it" });
  assert.equal(typeof projects.buildReworkBody("").error, "string");
  assert.equal(typeof projects.buildReworkBody("a\nb").error, "string");
  assert.equal(typeof projects.buildReworkBody("x".repeat(201)).error, "string");
});

test("buildWaiveBody refuses empty and multi-line reasons", () => {
  assert.deepEqual(projects.buildWaiveBody(" known flake "), { waive_reason: "known flake" });
  assert.equal(typeof projects.buildWaiveBody("").error, "string");
  assert.equal(typeof projects.buildWaiveBody("a\nb").error, "string");
  assert.equal(typeof projects.buildWaiveBody("x".repeat(201)).error, "string");
});

test("buildCancelBody keeps reason and force only when set", () => {
  assert.deepEqual(projects.buildCancelBody("", false), {});
  assert.deepEqual(projects.buildCancelBody(" why ", true), { reason: "why", force: true });
});

test("cancelTitle names the later plans of a series", () => {
  assert.equal(projects.cancelTitle({ id: "030" }), "Cancel job 030");
  assert.equal(projects.cancelTitle({ id: "030", series: { id: "S7", index: 1, total: 5 } }), "Cancel job 030 and the later plans of S7");
  assert.equal(projects.cancelTitle({ id: "034", series: { id: "S7", index: 5, total: 5 } }), "Cancel job 034");
  assert.equal(projects.cancelTitle({ id: "040", series: { index: 1, total: 2 } }), "Cancel job 040");
});

const budget = (limit, used, resetsAt = "2026-10-18T00:00:00Z") => ({ days: 14, projects: [], dailyBudget: { limit, used, resetsAt } });

test("budgetStrip is none without a dailyBudget", () => {
  assert.equal(projects.budgetStrip({ days: 14, projects: [] }).level, "none");
  assert.equal(projects.budgetStrip(null).level, "none");
  assert.equal(projects.budgetStrip({ dailyBudget: null }).level, "none");
  assert.equal(projects.budgetStrip(budget(0, 5)).level, "none");
  assert.equal(projects.budgetStrip(budget("x", 5)).level, "none");
  assert.equal(projects.budgetStrip(budget(100, -1)).level, "none");
  assert.equal(projects.budgetStrip({ days: 1 }).text, "");
});

test("budgetStrip levels follow the share used", () => {
  assert.equal(projects.budgetStrip(budget(100, 79)).level, "ok");
  assert.equal(projects.budgetStrip(budget(100, 0)).level, "ok");
  assert.equal(projects.budgetStrip(budget(100, 80)).level, "warn");
  assert.equal(projects.budgetStrip(budget(100, 99)).level, "warn");
  assert.equal(projects.budgetStrip(budget(100, 100)).level, "stop");
  assert.equal(projects.budgetStrip(budget(100, 250)).level, "stop");
});

test("budgetStrip formats counts and shows the reset time in UTC", () => {
  const strip = projects.budgetStrip(budget(5000000, 1234567));
  assert.match(strip.text, /1,234,567/);
  assert.match(strip.text, /5,000,000/);
  assert.match(strip.text, /24%/);
  assert.match(strip.text, /2026-10-18 00:00 UTC/);
});

test("budgetStrip says new runs are waiting at the limit", () => {
  const strip = projects.budgetStrip(budget(100, 100));
  assert.match(strip.text, /New runs are waiting/);
  assert.match(strip.text, /2026-10-18 00:00 UTC/);
});

test("budgetStrip text holds numbers and a fixed phrase only", () => {
  const hostile = projects.budgetStrip(budget(100, 50, "<img src=x onerror=1>"));
  assert.ok(!/[<>"&]/.test(hostile.text));
  assert.ok(!hostile.text.includes("img"));
  const odd = projects.budgetStrip({ dailyBudget: { limit: "<b>100</b>", used: "<i>1</i>", resetsAt: "<x>" } });
  assert.equal(odd.level, "none");
  assert.ok(!/[<>]/.test(odd.text));
});

test("budgetStrip is global: it takes only the usage reply, never a project", () => {
  assert.equal(projects.budgetStrip.length, 1);
});

test("versionLabel shows the dashboard version in root mode", () => {
  const label = projects.versionLabel({ dashboard: "0.1.6" });
  assert.deepEqual(label, { text: "v0.1.6", title: "dashboard 0.1.6", warn: false });
});

test("versionLabel shows the factoryd version and lists all three in home mode", () => {
  const label = projects.versionLabel({ dashboard: "0.1.6", factoryd: "0.1.6", factory: "0.1.6" });
  assert.equal(label.text, "v0.1.6");
  assert.equal(label.title, "dashboard 0.1.6, factoryd 0.1.6, factory 0.1.6");
  assert.equal(label.warn, false);
});

test("versionLabel warns when the versions differ", () => {
  const label = projects.versionLabel({ dashboard: "0.1.6", factoryd: "0.1.7", factory: "0.1.6" });
  assert.equal(label.text, "v0.1.7");
  assert.equal(label.warn, true);
  assert.match(label.title, /The versions differ/);
});

test("versionLabel adds why a version is missing", () => {
  const label = projects.versionLabel({ dashboard: "0.1.6", apiError: "factoryd is down", factoryError: "no binary" });
  assert.equal(label.text, "v0.1.6");
  assert.equal(label.warn, false);
  assert.match(label.title, /factory: no binary/);
  assert.match(label.title, /factoryd is down/);
});

test("versionLabel ignores replies without a sane dashboard version", () => {
  assert.equal(projects.versionLabel(null).text, "");
  assert.equal(projects.versionLabel({}).text, "");
  assert.equal(projects.versionLabel({ dashboard: "<b>x</b>" }).text, "");
  assert.equal(projects.versionLabel({ dashboard: "0.1.6", factoryd: "<i>" }).text, "v0.1.6");
});

test("jobActions drops approve while open changes wait on a missing review", () => {
  const blocked = {
    stage: "needs-human",
    last_review: { verdict: "changes", blockers: 3 },
    reviews: { code: "changes", security: "failed" },
  };
  assert.equal(projects.approveBlocked(blocked), true);
  assert.deepEqual(projects.jobActions(blocked), ["rework", "cancel"]);
  assert.deepEqual(projects.jobActions({ ...blocked, park_resume: "review" }), ["retry", "cancel"]);
  assert.deepEqual(projects.jobActions({ ...blocked, stage: "approve" }), ["cancel"]);
  const passed = { ...blocked, reviews: { code: "changes", security: "pass" } };
  assert.equal(projects.approveBlocked(passed), false);
  assert.deepEqual(projects.jobActions(passed), ["approve", "rework", "cancel"]);
  assert.deepEqual(projects.jobActions({ ...passed, park_resume: "review" }), ["retry", "approve", "cancel"]);
});

test("jobActions offers approve for failed checks only", () => {
  const failed = { stage: "needs-human", park_resume: "rereview", park_kind: "checks-failed" };
  assert.deepEqual(projects.jobActions(failed), ["retry", "approve", "rework", "cancel"]);
  assert.ok(projects.jobActions({ ...failed, park_resume: "" }).includes("approve"));
  const open = { ...failed, last_review: { verdict: "changes", blockers: 1 }, reviews: { code: "pending" } };
  assert.ok(projects.jobActions(open).includes("approve"));
  for (const kind of ["setup-failed", "builder-tampered"]) {
    for (const park_resume of ["build", ""]) {
      assert.ok(!projects.jobActions({ stage: "needs-human", park_resume, park_kind: kind }).includes("approve"));
    }
  }
});

test("buildOverrideBody sends one reason", () => {
  assert.deepEqual(projects.buildOverrideBody(" flaky ", false), { override_reason: "flaky" });
  assert.deepEqual(projects.buildOverrideBody(" flaky ", true), { override_reason: "flaky", waive_reason: "flaky" });
  assert.equal(projects.buildOverrideBody("  ", false).error, "Enter a reason to approve this job.");
  assert.ok(projects.buildOverrideBody("a\nb", false).error);
  assert.ok(projects.buildOverrideBody("x".repeat(201), false).error);
});

test("overrideWarning says what was not reviewed", () => {
  const base = { stage: "needs-human", park_kind: "checks-failed", reason: "checks failed: cargo test", reviews: { code: "pass" } };
  assert.equal(projects.overrideWarning(base), "checks failed: cargo test.");
  const open = { ...base, reviews: { code: "pending" }, last_review: { verdict: "changes", blockers: 2 } };
  const text = projects.overrideWarning(open);
  assert.ok(text.startsWith("checks failed: cargo test."));
  assert.ok(text.includes("The last fix was not reviewed."));
  assert.ok(text.includes("2 review blockers are still open."));
  assert.ok(projects.overrideWarning({ ...open, last_review: { verdict: "changes", blockers: 1 } }).includes("1 review blocker is still open."));
});

test("overrideWarning ends the reason with one mark", () => {
  const job = (reason) => ({ stage: "needs-human", park_kind: "checks-failed", reason, reviews: {} });
  assert.equal(projects.overrideWarning(job("checks failed")), "checks failed.");
  for (const reason of ["done.", "what!", "why?", "failed:"]) {
    assert.equal(projects.overrideWarning(job(reason)), reason);
  }
});

const SHA = "a".repeat(40);
const STUCK = { id: "007", stage: "needs-human", park_kind: "checks-failed", reason: "checks failed", reviews: {} };

test("dialogView shows force on cancel only", () => {
  const job = { id: "007", stage: "needs-human" };
  for (const action of ["rework", "waive", "override"]) {
    assert.equal(projects.dialogView(action, "007", job).force, false, action);
  }
  assert.equal(projects.dialogView("cancel", "007", job).force, true);
  assert.equal(projects.dialogView("approve", "007", job), null);
});

test("dialogView names the action", () => {
  const view = (action) => projects.dialogView(action, "007", STUCK);
  const pick = ({ title, label, submit }) => ({ title, label, submit });
  assert.deepEqual(pick(view("rework")), { title: "Rework job 007", label: "Note for the builder ", submit: "Confirm" });
  assert.deepEqual(pick(view("cancel")), { title: "Cancel job 007", label: "Reason (optional) ", submit: "Confirm" });
  assert.deepEqual(pick(view("waive")), { title: "Approve job 007 with open blockers", label: "Why merge with open blockers? ", submit: "Confirm" });
  assert.deepEqual(pick(view("override")), { title: "Approve job 007 with failed checks", label: "Why merge with failed checks? ", submit: "Approve anyway" });
  const series = { id: "007", series: { id: "s1", index: 1, total: 2 } };
  assert.equal(projects.dialogView("cancel", "007", series).title, "Cancel job 007 and the later plans of s1");
});

test("dialogView warns on an override only", () => {
  assert.equal(projects.dialogView("override", "007", STUCK).warning, projects.overrideWarning(STUCK));
  for (const action of ["rework", "cancel", "waive"]) {
    assert.equal(projects.dialogView(action, "007", STUCK).warning, "", action);
  }
});

test("dialogView works without a job", () => {
  assert.equal(projects.dialogView("cancel", "007", undefined).title, "Cancel job 007");
  assert.equal(projects.dialogView("override", "007", undefined).warning, "");
});

test("dialogBody sends the commit the dialog opened with", () => {
  assert.deepEqual(projects.dialogBody("approve", { head: SHA }), { head: SHA });
  assert.deepEqual(projects.dialogBody("waive", { note: "ok", head: SHA }), { waive_reason: "ok", head: SHA });
  assert.deepEqual(projects.dialogBody("override", { note: "ok", blockers: true, head: SHA }), {
    override_reason: "ok",
    waive_reason: "ok",
    head: SHA,
  });
  assert.deepEqual(projects.dialogBody("override", { note: "ok", blockers: false, head: SHA }), { override_reason: "ok", head: SHA });
});

test("an approve without a commit sends no head", () => {
  for (const action of ["approve", "waive", "override"]) {
    for (const head of [undefined, null, ""]) {
      const body = projects.dialogBody(action, { note: "ok", head });
      assert.ok(!("head" in body), `${action} ${head}`);
    }
  }
});

test("rework and cancel never send a head", () => {
  assert.deepEqual(projects.dialogBody("rework", { note: "fix it", head: SHA }), { note: "fix it" });
  assert.deepEqual(projects.dialogBody("cancel", { note: "old", force: true, head: SHA }), { reason: "old", force: true });
});

test("dialogBody passes an error on", () => {
  const same = [
    ["waive", projects.buildWaiveBody("")],
    ["override", projects.buildOverrideBody("", false)],
    ["rework", projects.buildReworkBody("")],
  ];
  for (const [action, expected] of same) {
    const body = projects.dialogBody(action, { note: "", head: SHA });
    assert.equal(body.error, expected.error, action);
    assert.ok(!("head" in body), action);
  }
});

test("a hidden dialog label is hidden by the styles", () => {
  const css = require("node:fs").readFileSync(require("node:path").join(__dirname, "../static/dashboard.css"), "utf8");
  assert.ok(css.includes(".act-dialog label[hidden] { display: none; }"));
});
