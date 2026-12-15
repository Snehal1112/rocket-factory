"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const board = require("../static/board.js");

function makeJob(overrides) {
  return Object.assign(
    {
      id: "001",
      slug: "fix-import",
      created: "2026-10-13",
      feature: "Fix the import bug",
      branch: "factory/001-fix-import",
      stage: "build",
      round: 0,
      reason: null,
      stage_since: 100,
      seconds_in_stage: 75,
      reviews: { security: "pending", ux: "pending", ui: "pending", code: "pending" },
      agents: [],
    },
    overrides,
  );
}

function makeState(jobs, extra) {
  return Object.assign(
    { generated_at: 200, board_error: null, jobs, unassigned_agents: [] },
    extra,
  );
}

test("escapeHtml escapes the five dangerous characters and tolerates null", () => {
  assert.equal(board.escapeHtml(`<a href="x">'&'</a>`), "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;");
  assert.equal(board.escapeHtml(null), "");
  assert.equal(board.escapeHtml(undefined), "");
});

test("formatAge", () => {
  assert.equal(board.formatAge(-5), "0s");
  assert.equal(board.formatAge(Number.NaN), "0s");
  assert.equal(board.formatAge(12.9), "12s");
  assert.equal(board.formatAge(180), "3m");
  assert.equal(board.formatAge(3900), "1h 05m");
  assert.equal(board.formatAge(2 * 86400 + 5), "2d");
});

test("clock gives hh:mm:ss", () => {
  assert.match(board.clock(1760000000), /^\d\d:\d\d:\d\d$/);
});

test("reviewChip shows role and state as text and whitelists the class", () => {
  const chip = board.reviewChip("security", "pass");
  assert.match(chip, /chip-pass/);
  assert.match(chip, />security pass</);
  const odd = board.reviewChip("code", '"><script>');
  assert.match(odd, /chip-pending/);
  assert.doesNotMatch(odd, /<script>/);
});

test("a failed reviewer shows as failed and asks for --without-review", () => {
  const chip = board.reviewChip("code", "failed");
  assert.match(chip, /chip-failed/);
  assert.match(chip, />code failed</);
  const job = makeJob({ stage: "needs-human", reviews: { code: "failed" } });
  const card = board.renderCard(job);
  assert.match(card, /factory approve 001 --without-review/);
  assert.match(card, /The review did not finish\./);
  assert.doesNotMatch(card, /The review has not run/);
});

test("approve command waits for security when it is present", () => {
  const job = makeJob({ stage: "needs-human", reviews: { code: "pass", security: "pending" } });
  assert.match(board.renderCard(job), /factory approve 001 --without-review/);
});

test("approve command ignores security when it is absent", () => {
  const job = makeJob({ stage: "needs-human", reviews: { code: "pass" } });
  const html = board.renderCard(job);
  assert.match(html, /factory approve 001</);
  assert.doesNotMatch(html, /--without-review/);
});

test("gate roles render as chips", () => {
  const job = makeJob({ stage: "review", reviews: { code: "pass", format: "pass", lint: "changes" } });
  const html = board.renderCard(job);
  assert.match(html, />lint changes</);
  const at = (text) => html.indexOf(text);
  assert.ok(at(">format pass<") >= 0 && at(">format pass<") < at(">lint changes<"), html);
  assert.ok(at(">lint changes<") < at(">code pass<"), html);
  assert.match(board.reviewChip("lint", "changes"), />lint changes</);
});

test("agentLine shows the live tool for a running agent", () => {
  const html = board.agentLine({
    agent_type: "factory-builder",
    status: "running",
    last_tool: "Edit",
    last_target: "src/App.tsx",
    tool_count: 14,
  });
  assert.match(html, /agent-running/);
  assert.match(html, />builder</);
  assert.match(html, /Edit src\/App\.tsx/);
  assert.match(html, /14 tools/);
  assert.match(html, />running</);
});

test("agentLine uses the singular for one tool call", () => {
  const html = board.agentLine({ agent_type: "factory-builder", status: "running", tool_count: 1 });
  assert.match(html, />1 tool</);
});

test("agentLine shows the last message for a finished agent and survives odd status", () => {
  const done = board.agentLine({ agent_type: "factory-ui-reviewer", status: "done", last_message: "VERDICT: APPROVE" });
  assert.match(done, /agent-done/);
  assert.match(done, /VERDICT: APPROVE/);
  const odd = board.agentLine({ agent_type: "x", status: '"><script>' });
  assert.match(odd, /agent-done/);
  assert.doesNotMatch(odd, /<script>/);
});

test("renderCard escapes the feature text", () => {
  const html = board.renderCard(makeJob({ feature: "<img src=x onerror=alert(1)>" }));
  assert.doesNotMatch(html, /<img/);
  assert.match(html, /&lt;img src=x onerror=alert\(1\)&gt;/);
});

test("renderCard shows id, slug, date, branch, round and age", () => {
  const html = board.renderCard(makeJob({ round: 1, stage_since: undefined }));
  assert.match(html, /001/);
  assert.match(html, /fix-import/);
  assert.match(html, /2026-10-13/);
  assert.match(html, /factory\/001-fix-import/);
  assert.match(html, /round 1</);
  assert.match(html, /1m in stage/);
});

test("renderCard shows review chips only from the review stage on", () => {
  assert.doesNotMatch(board.renderCard(makeJob({ stage: "build" })), /class="chip /);
  const review = board.renderCard(makeJob({ stage: "review", reviews: { security: "pass", ux: "skipped", ui: "skipped", code: "changes" } }));
  assert.match(review, /security pass/);
  assert.match(review, /ux skipped/);
  assert.match(review, /code changes/);
});

test("renderCard for needs-human shows the reason and the commands for that job", () => {
  const html = board.renderCard(makeJob({ id: "003", stage: "needs-human", reason: "touches the <trust gate>" }));
  assert.match(html, /touches the &lt;trust gate&gt;/);
  assert.match(html, /factory approve 003/);
  assert.match(html, /factory rework 003 &lt;note&gt;/);
});

test("a parked card shows the kind chip and the summary", () => {
  const html = board.renderCard(
    makeJob({
      stage: "needs-human",
      park_kind: "changes-remain",
      park_summary: "verdict changes, round 2 · [blocker] no <test>",
      reason: "changes remain after 2 fix rounds",
    }),
  );
  assert.match(html, new RegExp(board.parkKindLabel("changes-remain")));
  assert.match(html, /<p class="reason park-summary">verdict changes, round 2 · \[blocker\] no &lt;test&gt;<\/p>/);
  assert.match(html, /<p class="reason-detail">changes remain after 2 fix rounds<\/p>/);
});

test("card_without_a_summary_shows_the_reason", () => {
  const html = board.renderCard(makeJob({ stage: "needs-human", reason: "checks failed" }));
  assert.match(html, /<p class="reason">checks failed<\/p>/);
  assert.doesNotMatch(html, /park-summary|reason-detail/);
});

test("renderCard copes with missing optional fields", () => {
  const html = board.renderCard({ id: "009", stage: "spec" });
  assert.match(html, /009/);
});

test("renderBoard has the six stage columns in order with counts", () => {
  const state = makeState([makeJob({ stage: "build" }), makeJob({ id: "002", stage: "build" }), makeJob({ id: "003", stage: "spec" })]);
  const html = board.renderBoard(state);
  const titles = [...html.matchAll(/<h2>([A-Za-z ]+)</g)].map((m) => m[1]);
  assert.deepEqual(titles, ["Spec", "Build", "Review", "Approve", "Merged", "Needs human"]);
  assert.match(html, /column-build[\s\S]*?<span class="count">2</);
  assert.match(html, /class="empty"/);
});

test("renderBoard shows only the 10 newest merged jobs", () => {
  const jobs = [];
  for (let i = 1; i <= 12; i += 1) {
    jobs.push(makeJob({ id: String(i).padStart(3, "0"), stage: "merged", stage_since: i }));
  }
  const html = board.renderBoard(makeState(jobs));
  assert.equal((html.match(/<article class="card/g) || []).length, 10);
  assert.match(html, /data-job="012"/);
  assert.doesNotMatch(html, /data-job="001"/);
  assert.match(html, /<span class="count">12</);
});

test("renderBoard reports jobs with an unknown stage", () => {
  const html = board.renderBoard(makeState([makeJob({ stage: "teleporting" })]));
  assert.match(html, /1 job with an unknown stage/);
});

test("renderUnassigned lists agents without a job and nothing otherwise", () => {
  assert.equal(board.renderUnassigned(makeState([])), "");
  const state = makeState([], { unassigned_agents: [{ agent_type: "factory-approver", status: "running" }] });
  assert.match(board.renderUnassigned(state), /approver/);
});

test("the Recent activity feed is gone", () => {
  assert.equal(board.renderFeed, undefined);
  const html = board.renderBoard(makeState([makeJob({ stage: "build" })])) + board.renderUnassigned(makeState([]));
  assert.doesNotMatch(html, /Recent activity|class="feed"/);
});

test("every stage and the other agents are card panels", () => {
  const state = makeState([makeJob({ stage: "build" })], {
    unassigned_agents: [{ agent_type: "factory-approver", status: "running" }],
  });
  const boardHtml = board.renderBoard(state);
  assert.equal((boardHtml.match(/<section class="column panel /g) || []).length, 6);
  assert.match(board.renderUnassigned(state), /^<section class="panel">[\s\S]*<\/section>$/);
});

test("renderSummary asks for the user first when a job needs them", () => {
  const html = board.renderSummary(
    makeState([
      makeJob({ id: "003", stage: "needs-human", reason: "touches the <trust gate>", feature: "Rename <b>panel</b>" }),
      makeJob({ id: "004", stage: "build" }),
    ]),
  );
  assert.match(html, /summary-attention/);
  assert.match(html, />1 job needs you</);
  assert.match(html, /1 more job is still running\./);
  assert.match(html, /touches the &lt;trust gate&gt;/);
  assert.match(html, /Rename &lt;b&gt;panel&lt;\/b&gt;/);
  assert.doesNotMatch(html, /<b>/);
  assert.match(html, /factory approve 003/);
  assert.match(html, /factory rework 003 &lt;note&gt;/);
});

test("renderSummary uses the plural forms and lists at most three jobs", () => {
  const jobs = [1, 2, 3, 4].map((n) => makeJob({ id: `00${n}`, stage: "needs-human" }));
  const html = board.renderSummary(makeState(jobs));
  assert.match(html, />4 jobs need you</);
  assert.match(html, /Nothing else is running\./);
  assert.equal((html.match(/<li>/g) || []).length, 3);
});

test("renderSummary says nothing needs the user while jobs run", () => {
  const running = makeJob({ stage: "build", agents: [{ status: "running" }, { status: "done" }] });
  const html = board.renderSummary(makeState([running, makeJob({ id: "002", stage: "review" })]));
  assert.match(html, /summary-running/);
  assert.match(html, />2 jobs are in progress</);
  assert.match(html, /1 agent is working\. Nothing needs you right now\./);
  const quiet = board.renderSummary(makeState([makeJob({ stage: "approve" })]));
  assert.match(quiet, />1 job is in progress</);
  assert.match(quiet, /No agent is active at the moment/);
});

test("renderSummary does not count waiting plans as running", () => {
  const parked = [2, 3].map((n) => makeJob({ id: `00${n}`, stage: "spec" }));
  const needs = board.renderSummary(makeState([makeJob({ stage: "needs-human" }), ...parked]));
  assert.match(needs, /2 plans are waiting\./);
  assert.doesNotMatch(needs, /still running/);
  assert.doesNotMatch(needs, /Nothing else is running/);
  const building = board.renderSummary(makeState([makeJob({ stage: "build" }), ...parked]));
  assert.match(building, />1 job is in progress</);
  assert.match(building, /2 plans are waiting\./);
  const idle = board.renderSummary(makeState([makeJob({ id: "001", stage: "merged" }), ...parked]));
  assert.match(idle, /summary-idle/);
  assert.match(idle, />2 plans are waiting</);
  assert.match(idle, /factory run &lt;id&gt;/);
  assert.doesNotMatch(idle, /All caught up/);
});

test("a series-waiting park card offers retry and cancel but no approve", () => {
  const html = board.renderCard(
    makeJob({ stage: "needs-human", park_kind: "series-waiting", park_resume: "build", reason: "waiting for the earlier plan" }),
  );
  assert.match(html, /factory retry 001/);
  assert.match(html, /factory cancel 001/);
  assert.doesNotMatch(html, /factory approve/);
});

test("a checks-failed card with a resume offers retry and rework chips", () => {
  const html = board.renderCard(makeJob({ stage: "needs-human", park_kind: "checks-failed", park_resume: "rereview" }));
  assert.match(html, /factory retry 001/);
  assert.match(html, /factory rework 001/);
  assert.doesNotMatch(html, /factory approve 001"/);
  assert.match(html, /factory approve 001 --override/);
});

test("a series-waiting park in the needs-you list offers no approve", () => {
  const html = board.renderSummary(
    makeState([makeJob({ stage: "needs-human", park_kind: "series-waiting", park_resume: "build" })]),
  );
  assert.match(html, /factory retry 001/);
  assert.doesNotMatch(html, /factory approve/);
});

test("a cancelled job in the needs-you list offers only cleanup", () => {
  const html = board.renderSummary(makeState([makeJob({ stage: "needs-human", cancelled: true })]));
  assert.match(html, /factory cleanup 001/);
  assert.doesNotMatch(html, /factory approve/);
  assert.doesNotMatch(html, /factory rework/);
});

test("the merged column keeps only the last spec cards but counts all", () => {
  const specs = Array.from({ length: 13 }, (_, n) => makeSpec({ series_id: `S${n + 1}`, stage: "merged", stage_since: n + 1 }));
  const html = board.renderBoard(makeState([], { specs }));
  assert.match(html, /column-merged"><h2>Merged<span class="sub">[^<]*<\/span><span class="count">13<\/span>/);
  assert.equal((html.match(/data-spec="/g) || []).length, 10);
  assert.match(html, /data-spec="S13"/);
  assert.doesNotMatch(html, /data-spec="S3"/);
  board.taskChoice.clear();
});

test("renderSummary covers an empty board and a finished one", () => {
  const empty = board.renderSummary(makeState([]));
  assert.match(empty, /summary-idle/);
  assert.match(empty, />No jobs yet</);
  assert.match(empty, /\/factory &lt;feature&gt;/);
  const done = board.renderSummary(makeState([makeJob({ stage: "merged" }), makeJob({ id: "002", stage: "merged" })]));
  assert.match(done, />All caught up</);
  assert.match(done, /2 jobs merged\./);
});

test("renderSummary ignores a job with an unknown stage when counting running jobs", () => {
  const html = board.renderSummary(makeState([makeJob({ stage: "teleporting" })]));
  assert.doesNotMatch(html, /in progress/);
});

test("headerStatus", () => {
  assert.equal(board.headerStatus(makeState([]), null, 200).level, "ok");
  assert.match(board.headerStatus(makeState([]), null, 200).text, /^Live, updated \d\d:\d\d:\d\d$/);
  assert.equal(board.headerStatus(null, "HTTP 500", null).text, "Server unreachable");
  assert.match(board.headerStatus(null, "boom", 150).text, /^Server unreachable, last update \d\d:\d\d:\d\d$/);
  assert.equal(board.headerStatus(null, "boom", 150).level, "error");
  const warn = board.headerStatus(makeState([], { board_error: "board.json is invalid: x" }), null, 200);
  assert.equal(warn.level, "warn");
  assert.equal(warn.text, "board.json is invalid: x");
  assert.equal(board.headerStatus(null, null, null).level, "warn");
  assert.equal(board.headerStatus(null, null, null).text, "Connecting");
});

test("renderCard shows a segmented progress bar under the title", () => {
  const plan = {
    title: "Prove mTLS",
    goal: "Close the issue with evidence.",
    tasks: [
      { number: 1, title: "First", status: "done" },
      { number: 2, title: "Second", status: "active" },
      { number: 3, title: "Third", status: "bogus" },
    ],
  };
  const html = board.renderCard(makeJob({ plan }));
  assert.match(html, /1\/3 tasks done/);
  assert.equal((html.match(/class="seg seg-/g) || []).length, 3);
  assert.match(html, /seg-pending/);
  assert.ok(html.indexOf("class=\"feature\"") < html.indexOf("class=\"progress\""));
  assert.match(html, /Task 2<\/span> Second/);
  assert.match(html, /Close the issue with evidence\./);
});

test("renderCard without a plan says the plan is being written in the spec stage", () => {
  assert.match(board.renderCard(makeJob({ stage: "spec" })), /Plan is being written/);
  assert.match(board.renderCard(makeJob({ stage: "build" })), /No task list found/);
});

test("renderCard escapes plan text and keeps running agents open", () => {
  const plan = { title: "<b>x</b>", goal: null, tasks: [{ number: 1, title: "<i>t</i>", status: "pending" }] };
  const agents = [
    { agent_id: "a", agent_type: "factory-builder", status: "running", started_ts: 1, tool_count: 1 },
    { agent_id: "b", agent_type: "agent", status: "done", started_ts: 1, ended_ts: 2, tool_count: 0 },
  ];
  const html = board.renderCard(makeJob({ plan, agents }));
  assert.doesNotMatch(html, /<b>x<\/b>|<i>t<\/i>/);
  assert.match(html, /<details class="agents-box"[^>]* open>/);
  assert.match(html, /1 working, 1 finished/);
});

const TASKS_PLAN = {
  title: "Plan one",
  goal: "Do the thing.",
  tasks: [
    { number: 1, title: "First", status: "done" },
    { number: 2, title: "Second", status: "active" },
  ],
};

test("the plan task list is a collapsible section with a done count in its summary", () => {
  const html = board.renderCard(makeJob({ plan: TASKS_PLAN }));
  assert.match(html, /<details class="tasks-box" data-tasks="001" open>/);
  assert.match(html, /<summary>Tasks <span class="agents-sum">1\/2 done<\/span><\/summary>/);
  // The title and goal stay outside the collapsible part, the list is inside it.
  assert.ok(html.indexOf('class="plan-title"') < html.indexOf('class="tasks-box"'));
  assert.ok(html.indexOf('class="tasks-box"') < html.indexOf('<ol class="tasks">'));
  assert.match(html, /Task 2<\/span> Second/);
});

test("the task list is open for a running job, closed once merged, and the user's choice wins", () => {
  board.taskChoice.clear();
  assert.match(board.renderCard(makeJob({ stage: "build", plan: TASKS_PLAN })), /class="tasks-box"[^>]* open>/);
  assert.doesNotMatch(board.renderCard(makeJob({ stage: "merged", plan: TASKS_PLAN })), /class="tasks-box"[^>]* open>/);
  board.taskChoice.set("001", false);
  assert.doesNotMatch(board.renderCard(makeJob({ stage: "build", plan: TASKS_PLAN })), /class="tasks-box"[^>]* open>/);
  board.taskChoice.set("001", true);
  assert.match(board.renderCard(makeJob({ stage: "merged", plan: TASKS_PLAN })), /class="tasks-box"[^>]* open>/);
  board.taskChoice.clear();
});

test("a plan with a title but no tasks has no empty collapsible section", () => {
  const html = board.renderCard(makeJob({ plan: { title: "Only a title", goal: null, tasks: [] } }));
  assert.doesNotMatch(html, /tasks-box/);
});

function chipsOf(html) {
  const found = html.match(/<div class="chips">([\s\S]*?)<\/div>/);
  return found ? found[1] : "";
}

test("review chips show only the roles the job has, in the usual order", () => {
  const only = chipsOf(board.renderCard(makeJob({ stage: "review", reviews: { code: "pass" } })));
  assert.match(only, /code/);
  assert.doesNotMatch(only, /security|\bux\b|\bui\b/);
  // A v1 job still shows all four, and a map in another key order is shown in the usual order.
  const four = chipsOf(
    board.renderCard(makeJob({ stage: "review", reviews: { code: "pass", ui: "skipped", security: "pass", ux: "skipped" } })),
  );
  assert.ok(four.indexOf("security") < four.indexOf("ux"));
  assert.ok(four.indexOf("ux") < four.indexOf("ui"));
  assert.ok(four.indexOf("ui") < four.indexOf("code"));
  // A job with no review state yet still shows the one review that will run.
  const none = chipsOf(board.renderCard(makeJob({ stage: "review", reviews: {} })));
  assert.match(none, /code/);
  assert.doesNotMatch(none, /security/);
});

test("a long agent message that was cut mid-word starts at a whole word with an ellipsis", () => {
  const cut = "g was committed. " + "word ".repeat(60); // exactly the length the driver keeps, so a cut is likely
  const text = cut.slice(0, 300);
  const agent = { agent_id: "a", agent_type: "builder", status: "done", started_ts: 1, ended_ts: 2, tool_count: 1, last_message: text };
  const html = board.renderCard(makeJob({ agents: [agent] }));
  assert.match(html, /… was committed\./);
  assert.doesNotMatch(html, /[>\s]g was committed/);
  const short = { ...agent, last_message: "Done and committed." };
  assert.match(board.renderCard(makeJob({ agents: [short] })), /Done and committed\./);
  assert.doesNotMatch(board.renderCard(makeJob({ agents: [short] })), /… Done/);
});

test("backticks in plan text become code, and the text inside stays escaped", () => {
  const plan = {
    title: "Use `criterion` here",
    goal: null,
    tasks: [{ number: 1, title: "criterion and the `resolve` bench", status: "pending" }, { number: 2, title: "a `<b>x</b>` b", status: "pending" }],
  };
  const html = board.renderCard(makeJob({ plan }));
  assert.match(html, /criterion and the <code>resolve<\/code> bench/);
  assert.match(html, /Use <code>criterion<\/code> here/);
  assert.match(html, /<code>&lt;b&gt;x&lt;\/b&gt;<\/code>/);
  assert.doesNotMatch(html, /`/);
});

test("the column subtitles describe the v3 flow, not the v1 agents", () => {
  const subs = board.STAGES.map((stage) => stage.sub).join(" | ");
  assert.doesNotMatch(subs, /Spec writer|Four reviewers|Approver/);
  assert.match(board.STAGES.find((stage) => stage.key === "review").sub, /check/i);
});

test("renderCard hides time in stage for merged and needs-human cards", () => {
  assert.match(board.renderCard(makeJob({ stage: "build" })), /in stage/);
  assert.doesNotMatch(board.renderCard(makeJob({ stage: "merged" })), /in stage/);
  assert.doesNotMatch(board.renderCard(makeJob({ stage: "needs-human", reason: "x" })), /in stage/);
});

test("durationsLine shows per-stage times and marks the current one", () => {
  const html = board.durationsLine(
    makeJob({
      stage_durations: [
        { stage: "spec", seconds: 120, current: false },
        { stage: "build", seconds: 1860, current: true },
      ],
    }),
  );
  assert.match(html, /Spec 2m/);
  assert.match(html, /Build 31m/);
  assert.match(html, /duration-now/);
});

test("durationsLine ignores bad entries and shows nothing without data", () => {
  assert.equal(board.durationsLine(makeJob({})), "");
  const html = board.durationsLine(
    makeJob({
      stage_durations: [
        { stage: "<script>", seconds: 5 },
        { stage: "build", seconds: Number.NaN },
        { stage: "review", seconds: 60 },
      ],
    }),
  );
  assert.doesNotMatch(html, /script|NaN/);
  assert.match(html, /Review 1m/);
});

test("seriesChip shows plan k of N and hides for a single plan or bad numbers", () => {
  assert.match(board.seriesChip({ index: 2, total: 4 }), />plan 2 of 4</);
  assert.equal(board.seriesChip({ index: 1, total: 1 }), "");
  assert.equal(board.seriesChip(null), "");
  assert.equal(board.seriesChip({ index: "x", total: "y" }), "");
  assert.match(board.seriesChip({ index: 9, total: 4 }), />plan 4 of 4</);
  assert.match(board.seriesChip({ index: 0, total: 4 }), />plan 1 of 4</);
});

test("renderCard puts the series chip in the card head", () => {
  assert.match(board.renderCard(makeJob({ series: { index: 2, total: 3 } })), /plan 2 of 3/);
  assert.doesNotMatch(board.renderCard(makeJob({})), /class="series"/);
});

test("tokensBar tooltip says live and drops the raw figure when the view is live", () => {
  const html = board.tokensBar(makeJob({ token_view: { weighted: 250000, raw: 0, budget: 3000000, fraction: 0.083, live: true } }));
  assert.ok(html.includes("250K"), html);
  assert.ok(html.includes("including the agent that is running"), html);
  assert.ok(!html.includes("Raw:"), html);
  const settled = board.tokensBar(makeJob({ token_view: { weighted: 250000, raw: 1900000, budget: 3000000, fraction: 0.083, live: false } }));
  assert.ok(settled.includes("Raw: 1.9M"), settled);
  assert.ok(!settled.includes("running"), settled);
});

test("tokensBar shows weighted tokens, a bounded bar and a warning level", () => {
  assert.equal(board.tokensBar(makeJob({})), "");
  const half = board.tokensBar(makeJob({ token_view: { weighted: 1500000, raw: 9000000, budget: 3000000, fraction: 0.5 } }));
  assert.match(half, /1\.5M of 3M/);
  assert.match(half, /data-pct="50"/);
  assert.match(half, /tokens-ok/);
  const high = board.tokensBar(makeJob({ token_view: { weighted: 2500000, raw: 0, budget: 3000000, fraction: 0.83 } }));
  assert.match(high, /tokens-warn/);
  const over = board.tokensBar(makeJob({ token_view: { weighted: 9, raw: 0, budget: 3, fraction: 7 } }));
  assert.match(over, /data-pct="100"/);
  assert.match(over, /tokens-stop/);
  const bad = board.tokensBar(makeJob({ token_view: { weighted: "x", raw: 0, budget: 0, fraction: Number.NaN } }));
  assert.doesNotMatch(bad, /NaN|undefined/);
});

test("copyChip is a button that carries the escaped command", () => {
  const html = board.copyChip('factory rework 003 <note> "x"');
  assert.match(html, /^<button type="button" class="cmd" data-copy="/);
  assert.match(html, /data-copy="factory rework 003 &lt;note&gt; &quot;x&quot;"/);
  assert.doesNotMatch(html, /<note>/);
});

test("a needs-human card without a review verdict says so and offers approve --without-review", () => {
  for (const reviews of [{ code: "pending" }, { code: "running" }, {}]) {
    const card = board.renderCard(makeJob({ id: "003", stage: "needs-human", reason: "r", reviews }));
    assert.match(card, /The review has not run\./);
    assert.match(card, /data-copy="factory approve 003 --without-review"/);
    assert.doesNotMatch(card, /data-copy="factory approve 003"/);
  }
  const summary = board.renderSummary(makeState([makeJob({ id: "004", stage: "needs-human", reason: "r", reviews: { code: "pending" } })]));
  assert.match(summary, /data-copy="factory approve 004 --without-review"/);
});

test("a needs-human card with a review verdict keeps the plain approve and no warning", () => {
  const card = board.renderCard(makeJob({ id: "003", stage: "needs-human", reason: "r", reviews: { code: "pass" } }));
  assert.doesNotMatch(card, /The review has not run/);
  assert.doesNotMatch(card, /asked for changes/);
  assert.match(card, /data-copy="factory approve 003"/);
});

test("a needs-human card with open changes offers approve --waive", () => {
  const last_review = { round: 2, verdict: "changes", blockers: 3, file: "review-2.md" };
  const job = makeJob({ id: "003", stage: "needs-human", reason: "r", reviews: { code: "changes" }, last_review });
  assert.equal(board.openChanges(job), true);
  assert.equal(board.openChanges(makeJob({ last_review: { verdict: "approve" } })), false);
  assert.equal(board.openChanges(makeJob({})), false);
  const card = board.renderCard(job);
  assert.match(card, /data-copy="factory approve 003 --waive &quot;&lt;reason&gt;&quot;"/);
  assert.match(card, /The review asked for changes \(3 blockers\)\./);
  assert.doesNotMatch(card, /--without-review/);
});

test("round pips follow the round", () => {
  const card = board.renderCard(makeJob({ round: 3 }));
  assert.equal((card.match(/class="pip[ "]/g) || []).length, 3);
  assert.equal((card.match(/pip pip-on/g) || []).length, 3);
  assert.match(card, /round 3</);
  const none = board.renderCard(makeJob({ round: 0 }));
  assert.equal((none.match(/class="pip[ "]/g) || []).length, 2);
  assert.equal((board.renderCard(makeJob({ round: 9 })).match(/class="pip[ "]/g) || []).length, 6);
});

test("needs-human cards and the summary use copy chips for approve, rework and cancel", () => {
  const card = board.renderCard(makeJob({ id: "003", stage: "needs-human", reason: "r", reviews: { code: "pass" } }));
  assert.match(card, /data-copy="factory approve 003"/);
  assert.match(card, /data-copy="factory rework 003 &lt;note&gt;"/);
  assert.match(card, /data-copy="factory cancel 003"/);
  const summary = board.renderSummary(makeState([makeJob({ id: "004", stage: "needs-human", reason: "r", reviews: { code: "pass" } })]));
  assert.match(summary, /data-copy="factory approve 004"/);
});

test("renderLogNotice reports skipped log lines only when there are some", () => {
  assert.equal(board.renderLogNotice(makeState([])), "");
  assert.match(board.renderLogNotice(makeState([], { skipped_lines: 3 })), /3 event log lines skipped/);
  assert.match(board.renderLogNotice(makeState([], { skipped_lines: 1 })), /1 event log line skipped/);
  assert.match(board.renderLogNotice(makeState([], { skipped_lines: 2 })), /^<p class="warning">/);
});

test("clock shows dashes for a missing or invalid timestamp", () => {
  assert.equal(board.clock(undefined), "--:--:--");
  assert.equal(board.clock("soon"), "--:--:--");
});

test("render functions accept a missing state", () => {
  assert.doesNotThrow(() => board.renderBoard(null));
  assert.doesNotThrow(() => board.renderLogNotice(null));
  assert.doesNotThrow(() => board.renderSummary(null));
});

test("a job with an unknown stage is listed, not only counted", () => {
  const html = board.renderBoard(makeState([makeJob({ id: "007", stage: "limbo" })]));
  assert.match(html, /007/);
});

test("renderCard escapes slug, branch and reason", () => {
  const evil = "<img src=x onerror=alert(1)>";
  const html = board.renderCard(makeJob({ slug: evil, branch: evil, stage: "needs-human", reason: evil }), 200);
  assert.doesNotMatch(html, /<img/);
});

test("announcement is short and depends only on the level text", () => {
  assert.equal(board.announcement({ level: "ok", text: "Live, updated 10:00:01" }), "Dashboard is live");
  assert.equal(board.announcement({ level: "error", text: "Server unreachable" }), "Server unreachable");
});

test("a plan card shows which spec it belongs to", () => {
  const job = makeJob({ stage: "build", series: { index: 2, total: 5, id: "S2" } });
  const html = board.renderCard(job, 200, [{ series_id: "S2", title: "Baseline <b>benches</b>" }]);
  assert.match(html, />spec S2</);
  assert.match(html, /title="Spec S2: Baseline &lt;b&gt;benches&lt;\/b&gt;"/);
  assert.match(html, /plan 2 of 5/);
});

test("the spec chip works without spec titles and is left out for old jobs and one-plan series", () => {
  const chip = board.specChip({ index: 1, total: 3, id: "S9" }, undefined);
  assert.match(chip, />spec S9</);
  assert.match(chip, /title="Spec S9"/);
  assert.equal(board.specChip({ index: 1, total: 3 }, []), "");
  assert.equal(board.specChip({ index: 1, total: 1, id: "S1" }, []), "");
  assert.equal(board.specChip(null, []), "");
});

test("a plan card that has not started hides the empty sections and keeps the task list open", () => {
  const plan = { title: "Collection benches", goal: null, tasks: [{ number: 1, title: "the hook", status: "pending" }] };
  const extra = {
    series: { index: 2, total: 5, id: "S2" },
    plan,
    token_view: { weighted: 1, raw: 1, budget: 10, fraction: 0.1 },
    agents: [{ agent_id: "a", agent_type: "factory-builder", status: "running", tool_count: 1 }],
    worktree: "/tmp/wt",
  };
  const waiting = board.renderCard(makeJob(Object.assign({ stage: "spec" }, extra)), 200);
  assert.doesNotMatch(waiting, /Branch and files/);
  assert.doesNotMatch(waiting, /tokens-text/);
  assert.doesNotMatch(waiting, /Agent activity/);
  assert.match(waiting, /Task 1/);
  assert.match(waiting, /waiting/);
  assert.match(waiting, /<details class="tasks-box"[^>]* open/);
  const running = board.renderCard(makeJob(Object.assign({ stage: "build" }, extra)), 200);
  assert.match(running, /Branch and files/);
  assert.match(running, /tokens-text/);
  assert.match(running, /Agent activity/);
});

function makeSpec(overrides) {
  return Object.assign(
    {
      series_id: "S2",
      title: "Baseline benchmarks",
      goal: "Measure the hot paths.",
      stage: "spec",
      plans: [
        { job_id: "001", index: 1, title: "Harness", state: "merged" },
        { job_id: "002", index: 2, title: "Benches", state: "building" },
        { job_id: "003", index: 3, title: null, state: "waiting" },
      ],
    },
    overrides,
  );
}

test("the spec card shows the id, title, goal, plan rows and the done count", () => {
  const html = board.renderSpecCard(makeSpec());
  assert.match(html, /data-spec="S2"/);
  assert.match(html, />S2</);
  assert.match(html, /Baseline benchmarks/);
  assert.match(html, /Measure the hot paths/);
  assert.match(html, />3 plans</);
  assert.match(html, /1\/3 plans done/);
  assert.match(html, /Plan 1<\/span> Harness/);
  assert.match(html, /Plan 3<\/span>/);
  assert.match(html, /task-done/);
  assert.match(html, /task-active/);
  assert.match(html, /task-pending/);
  assert.match(html, />merged</);
  assert.match(html, />building</);
  assert.match(html, />waiting</);
  assert.equal((html.match(/class="seg seg-/g) || []).length, 3);
});

test("the spec card escapes titles and treats an unknown plan state as waiting", () => {
  const html = board.renderSpecCard(
    makeSpec({
      title: "<img src=x onerror=alert(1)>",
      plans: [{ job_id: "001", index: 1, title: "<script>x</script>", state: "exploding" }],
    }),
  );
  assert.doesNotMatch(html, /<img|<script>/);
  assert.match(html, /&lt;script&gt;/);
  assert.match(html, /task-pending/);
  assert.match(html, />waiting</);
});

test("a cancelled plan row and a needs-human row get their own look", () => {
  const html = board.renderSpecCard(
    makeSpec({
      stage: "needs-human",
      plans: [
        { job_id: "001", index: 1, title: "A", state: "cancelled" },
        { job_id: "002", index: 2, title: "B", state: "needs-human" },
      ],
    }),
  );
  assert.match(html, /task-cancelled/);
  assert.match(html, />cancelled</);
  assert.match(html, />needs human</);
  assert.match(html, /card-needs-human/);
});

test("the plan list is open while the series runs and closed once it merged, unless the user chose", () => {
  assert.match(board.renderSpecCard(makeSpec()), /<details class="tasks-box" data-tasks="spec-S2" open>/);
  assert.doesNotMatch(board.renderSpecCard(makeSpec({ stage: "merged" })), /data-tasks="spec-S2" open/);
  board.taskChoice.set("spec-S2", false);
  assert.doesNotMatch(board.renderSpecCard(makeSpec()), /data-tasks="spec-S2" open/);
  board.taskChoice.delete("spec-S2");
});

test("the board puts a spec card in its stage column and counts it", () => {
  const state = makeState([makeJob({ stage: "spec", id: "002" })], { specs: [makeSpec()] });
  const html = board.renderBoard(state);
  assert.match(html, /column-spec"><h2>Spec<span class="sub">[^<]*<\/span><span class="count">2<\/span>/);
  assert.match(html, /data-spec="S2"/);
  const merged = board.renderBoard(makeState([], { specs: [makeSpec({ stage: "merged" })] }));
  assert.match(merged, /column-merged"><h2>Merged<span class="sub">[^<]*<\/span><span class="count">1<\/span>[\s\S]*data-spec="S2"/);
});

test("a state from an older server without specs still renders the board", () => {
  const html = board.renderBoard(makeState([makeJob({ stage: "build" })]));
  assert.match(html, /column-build/);
  assert.doesNotMatch(html, /data-spec=/);
});

test("a needs-human card with details has a button, one without has none", () => {
  const withPark = board.renderCard(makeJob({ stage: "needs-human", reason: "why", has_park: true }), 200, []);
  assert.match(withPark, /<button type="button" class="cmd park-open" data-park="001">See what went wrong<\/button>/);
  const without = board.renderCard(makeJob({ stage: "needs-human", reason: "why" }), 200, []);
  assert.doesNotMatch(without, /data-park=/);
  const building = board.renderCard(makeJob({ stage: "build", has_park: true }), 200, []);
  assert.doesNotMatch(building, /data-park=/);
});

test("the card never contains the popup, so a repaint cannot close it", () => {
  const html = board.renderCard(makeJob({ stage: "needs-human", reason: "why", has_park: true }), 200, []);
  assert.doesNotMatch(html, /<dialog|park-text/);
});

test("parkKindLabel and parkKindClass cover every kind", () => {
  const red = ["checks-failed", "changes-remain", "builder-stopped", "builder-blocked", "builder-tampered", "commit-failed"];
  const amber = ["risky-diff", "diff-too-large", "budget-stopped", "builder-committed", "nothing-changed", "other"];
  for (const kind of red) assert.equal(board.parkKindClass(kind), "chip-changes", kind);
  for (const kind of amber) assert.equal(board.parkKindClass(kind), "chip-warn", kind);
  assert.equal(board.parkKindClass("something-new"), "chip-warn");
  assert.equal(board.parkKindLabel("checks-failed"), "Checks failed");
  assert.equal(board.parkKindLabel("builder-blocked"), "Builder blocked");
  assert.equal(board.parkKindLabel("builder-tampered"), "Builder changed a job file");
  assert.equal(board.parkKindLabel("other"), "Needs a human");
  assert.equal(board.parkKindLabel("something-new"), "Needs a human");
});

test("markLines marks the lines that matter and escapes the text", () => {
  const html = board.markLines(
    "error[E0432]: unresolved import\n  --> src/a.rs\ntest a::b ... FAILED\nthread 'x' panicked at src/c.rs:1\n[blocker] src/d.rs wrong\nFAIL cargo check\nall fine",
  );
  const hits = html.match(/class="ln ln-hit"/g) || [];
  assert.equal(hits.length, 5);
  assert.match(html, /<span class="ln">all fine<\/span>/);
  assert.match(html, /<span class="ln">  --&gt; src\/a.rs<\/span>/);
});

test("markLines escapes markup and keeps empty lines at full height", () => {
  const html = board.markLines('<script>alert("x")</script>\n\nlast\n');
  assert.doesNotMatch(html, /<script>/);
  assert.match(html, /&lt;script&gt;alert\(&quot;x&quot;\)&lt;\/script&gt;/);
  assert.match(html, /<span class="ln"> <\/span>/);
  // The trailing newline does not add a phantom last line.
  assert.equal((html.match(/class="ln/g) || []).length, 3);
});

test("markLines renders thousands of lines", () => {
  const text = Array.from({ length: 5000 }, (_, i) => `line ${i}`).join("\n");
  assert.equal((board.markLines(text).match(/class="ln/g) || []).length, 5000);
});

test("renderParkDialog shows the kind, reason, parts and next commands", () => {
  const job = makeJob({ stage: "needs-human", reason: "fallback" });
  const view = {
    kind: "checks-failed",
    reason: "checks failed after 2 fix rounds",
    at: 100,
    round: 3,
    next: ["factory rework 001 <note>"],
    parts: [
      { title: "Failing checks", source: "checks.md", text: "FAIL cargo check\nerror: boom", truncated: false },
      { title: "Cut log", source: "log", text: "tail", truncated: true },
    ],
  };
  const html = board.renderParkDialog(job, view, 220);
  assert.match(html, /<h2 id="park-title" class="park-title">checks failed after 2 fix rounds<\/h2>/);
  assert.match(html, /class="chip chip-changes">Checks failed</);
  assert.match(html, /parked 2m ago/);
  assert.match(html, /Failing checks/);
  assert.match(html, /checks\.md/);
  assert.match(html, /class="ln ln-hit">FAIL cargo check/);
  assert.match(html, /The start of this text was cut/);
  assert.match(html, /What to do next/);
  assert.match(html, /data-copy="factory rework 001 &lt;note&gt;"/);
  assert.match(html, /data-park-close/);
  assert.match(html, /class="park-note" role="status" hidden/);
});

test("renderParkDialog escapes the reason and survives missing fields", () => {
  const html = board.renderParkDialog(makeJob({ reason: null }), { reason: "<img onerror=x>" }, 10);
  assert.doesNotMatch(html, /<img/);
  assert.match(html, /&lt;img onerror=x&gt;/);
  assert.match(html, /No evidence was recorded for this park/);
  assert.doesNotMatch(html, /What to do next/);
  const bare = board.renderParkDialog(makeJob({ reason: null }), {}, 10);
  assert.match(bare, /Needs a human/);
});

test("parkMessage offers a retry only when asked", () => {
  const job = makeJob({});
  assert.match(board.parkMessage(job, "Loading.", false), /Loading\./);
  assert.doesNotMatch(board.parkMessage(job, "Loading.", false), /data-park-retry/);
  assert.match(board.parkMessage(job, "It failed.", true), /data-park-retry/);
  assert.match(board.parkMessage(job, "<b>", false), /&lt;b&gt;/);
});

const costs = {
  generated_at: 100,
  groups: {
    small: { n: 4, n_approx: 4, median: 280000, low: 220000, high: 370000, roles: { builder: 62 }, corrected: null },
    medium: { n: 2, n_approx: 1, median: 300000, low: 250000, high: 350000, roles: {}, corrected: { n: 1, median: 350000, low: 350000, high: 350000 } },
    all: { n: 6, n_approx: 5, median: 290000, low: 220000, high: 370000, roles: { builder: 62 }, corrected: null },
  },
  roles: { builder: 62, committer: 20, reviewer: 10, message: 8 },
};

test("the cost panel lists a row per group in order with median, range and notes", () => {
  const html = board.renderCostPanel(costs, 160);
  assert.match(html, /<h2[^>]*>Cost per job<\/h2>/);
  const order = ["small", "medium", "all"].map((g) => html.indexOf(`>${g}<`));
  assert.ok(order[0] > 0 && order[0] < order[1] && order[1] < order[2], html);
  assert.doesNotMatch(html, />complex</);
  assert.match(html, /280K/);
  assert.match(html, /220K to 370K/);
  assert.match(html, /4 of 4 approximate/);
  assert.match(html, /1 of 2 approximate/);
  assert.match(html, /few jobs/);
  assert.match(html, /updated 1m ago/);
  assert.match(html, /<div class="cost-head"><h2>Cost per job<\/h2><span class="cost-updated">updated 1m ago<\/span><\/div>/);
});

test("approximate medians carry a tilde with an explanation", () => {
  const html = board.renderCostPanel(costs, 160);
  assert.match(html, /280K <span class="approx" title="[^"]+">~<\/span>/);
});

test("corrected figures are listed when a group has them", () => {
  const html = board.renderCostPanel(costs, 160);
  assert.match(html, /Exact counts only/);
  assert.match(html, /medium: median 350K \(1 job\)/);
});

test("the role bar has a segment and a legend entry per known role", () => {
  const html = board.roleBar({ builder: 62, committer: 20, reviewer: 10, message: 8 });
  assert.equal((html.match(/class="role-seg role-(builder|committer|reviewer|message)" data-pct="\d+"/g) || []).length, 4);
  assert.match(html, /builder 62%/);
  assert.match(html, /role="img"/);
  assert.match(html, /aria-label="[^"]*builder 62%[^"]*"/);
});

test("an unknown or hostile role name is escaped and gets no class from file text", () => {
  const html = board.roleBar({ '<img onerror=x>': 40, builder: 60 });
  assert.doesNotMatch(html, /<img/);
  assert.match(html, /&lt;img onerror=x&gt; 40%/);
  assert.match(html, /class="role-seg role-other" data-pct="40"/);
  assert.equal(board.roleBar({}), "");
  assert.equal(board.roleBar(null), "");
});

test("group names are escaped and an unknown group is still listed after the known ones", () => {
  const html = board.renderCostPanel({ generated_at: 1, groups: { "<b>x</b>": { n: 1, n_approx: 0, median: 5, low: 5, high: 5, roles: {} } }, roles: {} }, 2);
  assert.doesNotMatch(html, /<b>x/);
  assert.match(html, /&lt;b&gt;x&lt;\/b&gt;/);
});

test("a group named like an object property renders as plain text", () => {
  const html = board.renderCostPanel({ generated_at: 1, groups: JSON.parse('{"constructor":{"n":1,"n_approx":0,"median":5,"low":5,"high":5,"roles":{}}}'), roles: {} }, 2);
  assert.match(html, /<th scope="row">constructor<\/th>/);
  assert.doesNotMatch(html, /function|native code/);
});

test("role shares are rounded and clamped, and a non-finite share is skipped", () => {
  const html = board.roleBar({ builder: 33.4, reviewer: Infinity, committer: 250 });
  assert.match(html, /builder 33%/);
  assert.match(html, /data-pct="33"/);
  assert.doesNotMatch(html, /reviewer|Infinity/);
  assert.match(html, /committer 100%/);
  assert.match(html, /data-pct="100"/);
});

test("the empty panel invites an action and does not throw on missing data", () => {
  for (const empty of [null, undefined, {}, { groups: {}, roles: {} }, { groups: { small: { n: 0 } }, roles: {} }]) {
    const html = board.renderCostPanel(empty, 10);
    assert.match(html, /No cost history yet/);
    assert.match(html, /data-copy="factory costs"/);
  }
});

const noFigures = { n_approx: 0, per_line: null, median_turns: null, resumed_pct: null, rework_pct: null, park_pct: null };
const trend = {
  warnings: ["marker late (job 099) is past the latest job"],
  markers: [
    {
      names: ["carry-cap-45k"], from: ["004"], cut: "005",
      groups: {
        small: {
          verdict: "fell", change_pct: -38,
          before: { n: 6, n_approx: 1, per_line: { n: 6, median: 1223, low: 900, high: 1500 }, median_turns: 21, resumed_pct: 40, rework_pct: 17, park_pct: 33 },
          after: { n: 5, n_approx: 0, per_line: { n: 5, median: 760, low: 700, high: 800 }, median_turns: 14, resumed_pct: 55, rework_pct: 0, park_pct: 20 },
        },
        medium: {
          verdict: "not-enough-data", change_pct: null,
          before: Object.assign({ n: 2 }, noFigures),
          after: Object.assign({ n: 4 }, noFigures),
        },
      },
    },
  ],
};

function trendWith(marker) {
  return { warnings: [], markers: [Object.assign({ names: ["m"], from: ["001"], cut: "002", groups: {} }, marker)] };
}

test("renderTrendPanel draws a block, a table and bars per marker", () => {
  const html = board.renderTrendPanel(trend);
  assert.match(html, /carry-cap-45k/);
  assert.match(html, /cut at 005/);
  assert.match(html, /<th scope="row">small<\/th>/);
  assert.match(html, /1223 tokens per line/);
  assert.match(html, /760 tokens per line/);
  assert.match(html, /-38%/);
  assert.match(html, /fell/);
  assert.equal((html.match(/<rect /g) || []).length, 2, "two bars for the one group with data");
  assert.match(html, /past the latest job/);
});

test("renderTrendPanel shows not enough data and draws no bars for that group", () => {
  const html = board.renderTrendPanel(trendWith({ groups: { medium: trend.markers[0].groups.medium } }));
  assert.match(html, /not enough data \(2 before, 4 after\)/);
  assert.doesNotMatch(html, /<rect /);
});

test("renderTrendPanel escapes marker names", () => {
  const html = board.renderTrendPanel(trendWith({ names: ["<b>x</b>"], groups: { small: trend.markers[0].groups.small } }));
  assert.match(html, /&lt;b&gt;x&lt;\/b&gt;/);
  assert.doesNotMatch(html, /<b>x<\/b>/);
});

test("renderTrendPanel gives the chart a title and each bar an aria-label", () => {
  const html = board.renderTrendPanel(trend);
  assert.match(html, /<svg[^>]*>\s*<title>/);
  assert.match(html, /aria-label="small before: 1223 tokens per line"/);
  assert.match(html, /aria-label="small after: 760 tokens per line"/);
});

test("renderTrendPanel shows only the warnings when there are no markers", () => {
  const html = board.renderTrendPanel({ markers: [], warnings: ["w"] });
  assert.match(html, /<p class="cost-note">w<\/p>/);
  assert.doesNotMatch(html, /<table/);
});

test("renderTrendPanel draws no bars when both medians are zero", () => {
  const side = { n: 3, n_approx: 0, per_line: { n: 3, median: 0, low: 0, high: 0 }, median_turns: 1, resumed_pct: 0, rework_pct: 0, park_pct: 0 };
  const html = board.renderTrendPanel(trendWith({ groups: { small: { verdict: "flat", change_pct: 0, before: side, after: side } } }));
  assert.doesNotMatch(html, /<rect /);
  assert.doesNotMatch(html, /NaN/);
});

test("renderTrendPanel says so when a marker has no groups", () => {
  assert.match(board.renderTrendPanel(trendWith({ groups: {} })), /No jobs with data around this cut/);
});

test("renderTrendPanel survives a malformed trend", () => {
  const bad = ["x", { markers: {} }, null, undefined, { markers: ["x", { groups: "y" }, { groups: { small: null } }], warnings: "w" }];
  for (const value of bad) assert.equal(typeof board.renderTrendPanel(value), "string");
  assert.equal(board.renderTrendPanel({ markers: {} }), "");
});

test("renderCostPanel without trend is unchanged", () => {
  assert.doesNotMatch(board.renderCostPanel(costs, 160), /cost-trend/);
});

test("renderCostPanel appends the trend after the role bar", () => {
  const html = board.renderCostPanel(Object.assign({}, costs, { trend }), 160);
  assert.ok(html.indexOf("cost-trend") > html.indexOf("role-bar"), html);
});

test("an unmerged card with an estimate shows the range, group and caveats", () => {
  const job = makeJob({ stage: "build", estimate: { group: "small", median: 280000, low: 220000, high: 370000, n: 4, n_approx: 4 } });
  const html = board.renderCard(job, 200, []);
  assert.match(html, /<p class="estimate">Estimated 220K to 370K weighted \(small, 4 jobs, 4 approximate\)<\/p>/);
  const few = makeJob({ stage: "spec", estimate: { group: "all", median: 10, low: 10, high: 10, n: 1, n_approx: 0 } });
  assert.match(board.renderCard(few, 200, []), /Estimated 10 to 10 weighted \(all sizes, 1 job, few jobs\)/);
});

test("a card without an estimate shows no estimate line", () => {
  const html = board.renderCard(makeJob({ stage: "build" }), 200, []);
  assert.doesNotMatch(html, /class="estimate"/);
  assert.equal(board.estimateLine(makeJob({})), "");
  assert.equal(board.estimateLine(makeJob({ estimate: "lots" })), "");
});

test("a merged card compares the actual cost with the estimate range", () => {
  const est = { group: "small", median: 280000, low: 220000, high: 370000, n: 4, n_approx: 0 };
  const within = board.estimateLine(makeJob({ stage: "merged", estimate: est, token_view: { weighted: 300000 } }));
  assert.match(within, /Cost 300K, estimate 220K to 370K: within the range/);
  assert.match(board.estimateLine(makeJob({ stage: "merged", estimate: est, token_view: { weighted: 220000 } })), /within the range/);
  assert.match(board.estimateLine(makeJob({ stage: "merged", estimate: est, token_view: { weighted: 370000 } })), /within the range/);
  assert.match(board.estimateLine(makeJob({ stage: "merged", estimate: est, token_view: { weighted: 370001 } })), /above the range/);
  assert.match(board.estimateLine(makeJob({ stage: "merged", estimate: est, token_view: { weighted: 100 } })), /below the range/);
  const noActual = board.estimateLine(makeJob({ stage: "merged", estimate: est }));
  assert.match(noActual, /Estimated 220K to 370K/);
  assert.doesNotMatch(noActual, /Cost /);
});

test("a failed intake draft shows its detail, closed and escaped", () => {
  const html = board.renderDraftCard(
    makeDraft({ slug: "issue-7", stage: "draft-failed", issue: 7, note: "too-big", detail: "<img src=x>\nsecond", detail_file: "/s/r.md" }),
  );
  assert.match(html, /<details class="draft-detail"><summary>Why<\/summary>/);
  assert.match(html, /&lt;img src=x&gt;/);
  assert.doesNotMatch(html, /<img/);
  assert.match(html, /\/s\/r\.md/);
  assert.doesNotMatch(board.renderDraftCard(makeDraft()), /draft-detail/);
});

function makeDraft(overrides) {
  return Object.assign(
    {
      slug: "dark-mode",
      feature: "Add a dark mode",
      stage: "interviewing",
      spec_file: "docs/specs/dark-mode.md",
      created: "2026-10-18",
      updated_at: 100,
      seconds_since_update: 90,
      stale: false,
    },
    overrides,
  );
}

test("a draft card shows slug, stage, age and copy chips", () => {
  const html = board.renderDraftCard(makeDraft());
  assert.match(html, /<article class="card card-spec card-draft" data-draft="dark-mode">/);
  assert.match(html, /dark-mode/);
  assert.match(html, /Draft/);
  assert.match(html, /Add a dark mode/);
  assert.match(html, /Interviewing/);
  assert.match(html, /1m/);
  assert.doesNotMatch(html, /stale/);
  assert.match(html, /data-copy="factory spec resume dark-mode"/);
  assert.match(html, /data-copy="factory cancel dark-mode"/);
  assert.match(html, /data-copy="docs\/specs\/dark-mode\.md"/);
  assert.doesNotMatch(html, /file:\/\//);
  assert.match(board.renderDraftCard(makeDraft({ stage: "writing-plans" })), /Writing plans/);
  assert.doesNotMatch(board.renderDraftCard(makeDraft({ spec_file: undefined })), /\.md/);
});

test("a stale draft shows a stale chip in text", () => {
  const html = board.renderDraftCard(makeDraft({ stale: true, seconds_since_update: 90000 }));
  assert.match(html, /<span class="chip chip-warn">stale<\/span>/);
});

test("draft text is escaped", () => {
  const html = board.renderDraftCard(
    makeDraft({ slug: "<b>x</b>", feature: "<img src=x>", stage: "<i>odd</i>", spec_file: "<s>.md" }),
  );
  assert.doesNotMatch(html, /<b>x|<img|<i>odd|<s>/);
  assert.match(html, /&lt;i&gt;odd&lt;\/i&gt;/);
});

test("drafts come first in the spec column and are counted", () => {
  const state = makeState([makeJob({ id: "005", stage: "spec" })], { drafts: [makeDraft()] });
  const html = board.renderBoard(state);
  const column = html.split('<section class="column panel column-spec">')[1].split("</section>")[0];
  assert.ok(column.indexOf("data-draft") >= 0 && column.indexOf("data-draft") < column.indexOf("data-job"));
  assert.match(column, /<span class="count">2<\/span>/);
});

test("a state without drafts still renders the board", () => {
  const html = board.renderBoard(makeState([makeJob()]));
  assert.doesNotMatch(html, /data-draft/);
  assert.match(html, /data-job="001"/);
  assert.match(board.renderBoard(makeState([], { drafts: null })), /Nothing here/);
});

test("a job spec warning shows on the card", () => {
  const html = board.renderCard(makeJob({ spec_warning: "no <decision> recorded" }), 200, []);
  assert.match(html, /<details class="spec-warning">/);
  assert.match(html, /<summary>Spec warnings \(1\)<\/summary>/);
  assert.match(html, /no &lt;decision&gt; recorded/);
  assert.doesNotMatch(board.renderCard(makeJob(), 200, []), /spec-warning/);
});

test("a_needs_human_card_shows_its_spec_warning_open", () => {
  const html = board.renderCard(makeJob({ stage: "needs-human", reason: "x", spec_warning: "a; b" }), 200, []);
  assert.match(html, /<details class="spec-warning" open>/);
  assert.match(html, /<summary>Spec warnings \(2\)<\/summary>/);
});

test("a_build_card_keeps_its_spec_warning_collapsed", () => {
  const html = board.renderCard(makeJob({ stage: "build", spec_warning: "a; b" }), 200, []);
  assert.match(html, /<details class="spec-warning">/);
  assert.doesNotMatch(html, /spec-warning" open/);
  assert.match(html, /<summary>Spec warnings \(2\)<\/summary>/);
});

test("the summary notes drafts and stale drafts", () => {
  const html = board.renderSummary(makeState([], { drafts: [makeDraft(), makeDraft({ slug: "b", stale: true })] }));
  assert.match(html, /2 drafts/);
  assert.match(html, /1 stale/);
  assert.doesNotMatch(board.renderSummary(makeState([])), /draft/);
});

test("an intake draft card shows the issue and no resume chip", () => {
  const html = board.renderDraftCard(
    makeDraft({ slug: "issue-7", stage: "drafting-from-issue", issue: 7, feature: "Fix it, #7", spec_file: undefined }),
  );
  assert.match(html, /Drafting from issue/);
  assert.match(html, /issue #7/);
  assert.match(html, /data-copy="factory cancel issue-7"/);
  assert.doesNotMatch(html, /factory spec resume/);
});

test("a failed intake draft shows its stage and reason code", () => {
  const html = board.renderDraftCard(
    makeDraft({ slug: "issue-7", stage: "draft-failed", issue: 7, note: "draft-refused" }),
  );
  assert.match(html, /Draft failed/);
  assert.match(html, /draft-refused/);
});

test("a draft note and an unknown stage are escaped", () => {
  const html = board.renderDraftCard(makeDraft({ note: "<img src=x>", stage: "<b>" }));
  assert.match(html, /&lt;img/);
  assert.match(html, /&lt;b&gt;/);
  assert.doesNotMatch(html, /<img/);
  assert.doesNotMatch(html, /<b>/);
});

test("a job card shows an issue chip only when intake_issue is set", () => {
  assert.match(board.renderCard(makeJob({ intake_issue: 7 })), /chip-issue[^>]*>issue #7</);
  assert.doesNotMatch(board.renderCard(makeJob({})), /chip-issue/);
  assert.equal(board.issueChip("x"), "");
});

test("a parked card with a resume stage offers retry first and drops rework", () => {
  const html = board.renderCard(
    makeJob({ id: "001", stage: "needs-human", project: "p", park_resume: "review", actions: ["retry", "approve", "cancel"] }),
  );
  const buttons = [...html.matchAll(/data-act="(\w+)"/g)].map((m) => m[1]);
  assert.equal(buttons[0], "retry");
  assert.match(html, /data-copy="factory retry 001"/);
  assert.ok(html.indexOf("factory retry 001") < html.indexOf("factory approve 001"));
  assert.match(html, /factory cancel 001/);
  assert.doesNotMatch(html, /factory rework/);
});

test("the summary shows the retry command for a job with a resume stage", () => {
  const html = board.renderSummary(makeState([makeJob({ id: "001", stage: "needs-human", park_resume: "merge" })]));
  assert.match(html, /factory retry 001/);
  assert.match(html, /factory approve 001/);
  assert.doesNotMatch(html, /factory rework/);
});

test("a cancelled card with a resume stage shows no retry command", () => {
  const html = board.renderCard(makeJob({ id: "001", stage: "needs-human", cancelled: true, park_resume: "review" }));
  assert.doesNotMatch(html, /factory retry/);
  const summary = board.renderSummary(makeState([makeJob({ id: "001", stage: "needs-human", cancelled: true, park_resume: "review" })]));
  assert.doesNotMatch(summary, /factory retry/);
});

test("a series-waiting park shows its label", () => {
  assert.equal(board.parkKindLabel("series-waiting"), "Waiting for the earlier plan");
  assert.equal(board.parkKindClass("series-waiting"), "chip-warn");
});

test("a review-failed park shows the Review failed label", () => {
  assert.equal(board.parkKindLabel("review-failed"), "Review failed");
  assert.equal(board.parkKindClass("review-failed"), "chip-warn");
  const html = board.renderCard(makeJob({ stage: "needs-human", park_kind: "review-failed" }));
  assert.match(html, /Review failed/);
});

test("a machine-waiting park shows its label and offers retry", () => {
  assert.equal(board.parkKindLabel("machine-waiting"), "Waiting for the machine");
  const html = board.renderCard(
    makeJob({ stage: "needs-human", park_kind: "machine-waiting", park_resume: "build", reason: "machine did not recover" }),
  );
  assert.match(html, /factory retry 001/);
  assert.doesNotMatch(html, /factory approve/);
});

test("machine-waiting and builder-stopped cards offer rework, series-waiting does not", () => {
  for (const kind of ["machine-waiting", "builder-stopped"]) {
    const html = board.renderCard(makeJob({ stage: "needs-human", park_kind: kind, park_resume: "build" }));
    assert.match(html, /factory rework 001/, kind);
    assert.doesNotMatch(html, /factory approve/, kind);
  }
  const series = board.renderCard(makeJob({ stage: "needs-human", park_kind: "series-waiting", park_resume: "build" }));
  assert.doesNotMatch(series, /factory rework/);
});

test("a setup-failed park shows its label and offers retry and rework", () => {
  assert.equal(board.parkKindLabel("setup-failed"), "Setup failed");
  assert.equal(board.parkKindClass("setup-failed"), "chip-changes");
  const html = board.renderCard(makeJob({ stage: "needs-human", park_kind: "setup-failed", park_resume: "build" }));
  assert.match(html, /factory retry 001/);
  assert.match(html, /factory rework 001/);
  assert.doesNotMatch(html, /factory approve/);
});

test("a card at build shows the machine wait text", () => {
  const html = board.renderCard(makeJob({ stage: "build", machine_wait: "network" }));
  assert.match(html, /waiting: network/);
  const plain = board.renderCard(makeJob({ stage: "build" }));
  assert.doesNotMatch(plain, /waiting:/);
});

test("approveCommand offers nothing while open changes wait on a missing review", () => {
  const blocked = {
    stage: "needs-human",
    last_review: { verdict: "changes", blockers: 3 },
    reviews: { code: "changes", security: "failed" },
  };
  const job = makeJob(blocked);
  assert.equal(board.approveBlocked(job), true);
  assert.equal(board.approveCommand(job), "");
  assert.doesNotMatch(board.renderCard(job), /factory approve/);
  assert.doesNotMatch(board.renderCard(makeJob({ ...blocked, park_resume: "review" })), /factory approve/);
  const passed = makeJob({ ...blocked, reviews: { code: "changes", security: "pass" } });
  assert.equal(board.approveBlocked(passed), false);
  assert.ok(board.approveCommand(passed).includes("--waive"));
  assert.match(board.renderCard(passed), /factory approve 001 --waive/);
});

const GATE_ORDER = [
  "spec-check", "spec-review", "series", "machine", "builder-guard", "builder", "checks", "format", "lint",
  "no-checks", "no-tests", "budget", "diff-cap", "review", "risk", "final-gate", "merge", "approve",
];
const GATE_STAGE = { "spec-check": "spec", "spec-review": "spec", series: "start", machine: "start", "builder-guard": "build", builder: "build", checks: "checks", format: "checks", lint: "checks", "no-checks": "checks", "no-tests": "checks", budget: "review", "diff-cap": "review", review: "review", risk: "review", "final-gate": "merge", merge: "merge", approve: "merge" };

// Builds 18 rows, not reached except the given states.
function gatesOf(states, stoppedAt) {
  const list = GATE_ORDER.map((gate) => {
    const state = (states || {})[gate] || "not-reached";
    return { gate, stage: GATE_STAGE[gate], state, detail: state === "not-reached" ? "" : `${gate} detail`, round: state === "not-reached" ? 0 : 1, history: "" };
  });
  return { list, stopped_at: stoppedAt || null };
}

test("the strip has 18 marks in card order", () => {
  const job = makeJob({ stage: "build", round: 1, gates: gatesOf({ "builder-guard": "pass" }) });
  const html = board.gateStrip(job);
  const marks = [...html.matchAll(/data-gate="([a-z-]+)"/g)].map((m) => m[1]);
  assert.deepEqual(marks, GATE_ORDER);
});

test("the strip is empty without a record", () => {
  assert.equal(board.gateStrip(makeJob({ gates: null })), "");
  assert.equal(board.gateStrip(makeJob({})), "");
});

test("the summary counts reached gates while running", () => {
  const job = makeJob({ stage: "build", gates: gatesOf({ "spec-check": "pass", "spec-review": "skipped", series: "running" }) });
  assert.equal(board.gateSummary(job), "3 / 18");
});

test("the summary names the stopped gate when parked", () => {
  const job = makeJob({ stage: "needs-human", gates: gatesOf({ checks: "fail" }, "checks") });
  assert.equal(board.gateSummary(job), "stopped at checks");
});

test("the summary of a merged job leaves out zero parts", () => {
  const states = {};
  GATE_ORDER.forEach((g, i) => { states[g] = i < 15 ? "pass" : "skipped"; });
  const job = makeJob({ stage: "merged", gates: gatesOf(states) });
  assert.equal(board.gateSummary(job), "15 passed · 3 skipped");
  states.lint = "note";
  assert.equal(board.gateSummary(makeJob({ stage: "merged", gates: gatesOf(states) })), "14 passed · 1 note · 3 skipped");
});

test("a merged job with a waived risk gate counts a note, not a failure", () => {
  const states = { builder: "pass", checks: "pass", review: "pass", risk: "waived", merge: "pass", approve: "pass" };
  const summary = board.gateSummary(makeJob({ stage: "merged", gates: gatesOf(states) }));
  assert.equal(summary, "5 passed · 1 note");
  assert.doesNotMatch(summary, /failed/);
});

test("the summary of a cancelled job", () => {
  const job = makeJob({ stage: "needs-human", cancelled: true, gates: gatesOf({ checks: "fail" }, "checks") });
  assert.equal(board.gateSummary(job), "cancelled");
});

test("a needs-human card opens the list", () => {
  board.taskChoice.clear();
  const job = makeJob({ stage: "needs-human", gates: gatesOf({ checks: "fail" }, "checks") });
  assert.match(board.renderCard(job), /<details class="gates" data-gates="gates-001" open>/);
});

test("a gate list the user closed stays closed on the next render", () => {
  board.taskChoice.clear();
  const parked = makeJob({ stage: "needs-human", gates: gatesOf({ checks: "fail" }, "checks") });
  board.taskChoice.set("gates-001", false);
  assert.match(board.renderCard(parked), /<details class="gates" data-gates="gates-001">/);
  // The choice belongs to one job, so another parked job still opens its list.
  assert.match(board.renderCard(Object.assign({}, parked, { id: "002" })), /<details class="gates" data-gates="gates-002" open>/);
  board.taskChoice.clear();
});

test("a gate list the user opened stays open on a running card", () => {
  board.taskChoice.clear();
  const running = makeJob({ stage: "build", gates: gatesOf({ builder: "pass" }) });
  assert.match(board.renderCard(running), /<details class="gates" data-gates="gates-001">/);
  board.taskChoice.set("gates-001", true);
  assert.match(board.renderCard(running), /<details class="gates" data-gates="gates-001" open>/);
  board.taskChoice.clear();
});

test("the_gate_list_is_a_details_element", () => {
  const html = board.renderCard(makeJob({ stage: "build", gates: gatesOf({ builder: "pass" }) }));
  assert.match(html, /<details class="gates" data-gates="gates-001">/);
  assert.match(html, /<summary[^>]*>(?:(?!<\/summary>)[\s\S])*data-gate="spec-check"/);
});

test("a_card_without_a_record_has_no_strip", () => {
  const html = board.renderCard(makeJob({ stage: "review", gates: null }));
  assert.doesNotMatch(html, /class="gates"/);
  assert.match(html, /class="chips"/);
});

test("a card with a record hides the review chips", () => {
  const html = board.renderCard(makeJob({ stage: "review", gates: gatesOf({ review: "running" }) }));
  assert.doesNotMatch(html, /class="chips"/);
});

test("the failing row shows the park reason", () => {
  const job = makeJob({ stage: "needs-human", park_summary: "checks failed", gates: gatesOf({ checks: "fail" }, "checks") });
  const row = board.renderCard(job).match(/<li class="gate-row[^"]*"[^>]*data-row="checks"[\s\S]*?<\/li>/)[0];
  assert.match(row, /class="gate-row fail"/);
  assert.match(row, /checks failed/);
});

test("gate details are escaped and not-reached marks are muted", () => {
  const g = gatesOf({ checks: "pass" });
  g.list[6].detail = "<img src=x>";
  const html = board.gateStrip(makeJob({ gates: g }));
  assert.doesNotMatch(html, /<img/);
  assert.match(html, /gm-not-reached/);
});

test("a stopped_at gate shows no stop mark or park reason once the job is not parked", () => {
  const job = makeJob({ stage: "merged", park_summary: "checks failed", reason: "checks failed", gates: gatesOf({ checks: "pass" }, "checks") });
  const html = board.renderCard(job);
  assert.doesNotMatch(html, /class="gate-row fail"/);
  assert.doesNotMatch(html, /gate-hit/);
  assert.doesNotMatch(html, /checks failed/);
});

test("the strip sits directly under the title and the chips stay put without a record", () => {
  const withGates = board.renderCard(makeJob({ stage: "review", gates: gatesOf({ review: "running" }) }));
  assert.match(withGates, /<p class="feature">[^<]*<\/p><details class="gates"/);
  const without = board.renderCard(makeJob({ stage: "review", gates: null }));
  assert.doesNotMatch(without, /<p class="feature">[^<]*<\/p><div class="chips"/);
  assert.ok(without.indexOf('class="chips"') > without.indexOf('class="meta"'));
});

const FAILED = { stage: "needs-human", park_kind: "checks-failed", park_resume: "rereview", reason: "checks failed: cargo test" };

test("a failed-checks card offers approve anyway", () => {
  const job = makeJob({ ...FAILED, reviews: { code: "pass" }, actions: ["retry", "approve", "rework", "cancel"] });
  const html = board.renderCard(job);
  assert.match(html, /<button[^>]*data-act-override="1"[^>]*>Approve anyway<\/button>/);
  assert.equal(board.approveCommand(job), 'factory approve 001 --override "<reason>"');
  assert.match(html, /data-copy="factory approve 001 --override &quot;&lt;reason&gt;&quot;"/);
});

test("open blockers add the waiver to the command", () => {
  const job = makeJob({
    ...FAILED,
    last_review: { round: 2, verdict: "changes", blockers: 2, file: "review-2.md" },
    reviews: { code: "pending", security: "pending" },
  });
  assert.equal(board.approveBlocked(job), false);
  assert.equal(board.approveCommand(job), 'factory approve 001 --override "<reason>" --waive "<reason>"');
  assert.match(board.renderCard(job), /factory approve 001 --override/);
});

test("a failed-checks card that resumes at build still shows the override chip", () => {
  const html = board.renderCard(makeJob({ ...FAILED, park_resume: "build", reviews: { code: "pass" } }));
  assert.match(html, /factory approve 001 --override/);
});

test("failed setup and tampering offer no approve", () => {
  for (const kind of ["setup-failed", "builder-tampered"]) {
    for (const park_resume of ["build", ""]) {
      const job = makeJob({ stage: "needs-human", park_kind: kind, park_resume, reason: "r", actions: ["retry", "rework", "cancel"] });
      const html = board.renderCard(job);
      assert.doesNotMatch(html, /factory approve/);
      assert.doesNotMatch(html, /Approve/);
      assert.equal(board.approveCommand(job), "");
    }
  }
});

test("a merged card counts failed gates", () => {
  const states = {};
  GATE_ORDER.forEach((g, i) => {
    states[g] = i < 13 ? "pass" : i === 13 ? "fail" : i === 14 ? "waived" : "not-reached";
  });
  assert.equal(board.gateSummary(makeJob({ stage: "merged", gates: gatesOf(states) })), "13 passed · 1 failed · 1 note");
});

test("an override reason is escaped", () => {
  const gates = gatesOf({ approve: "note" });
  gates.list.find((g) => g.gate === "approve").detail = '<b>x</b> "y"';
  const html = board.renderCard(makeJob({ stage: "merged", gates }));
  assert.doesNotMatch(html, /<b>x<\/b>/);
  assert.match(html, /&lt;b&gt;x&lt;\/b&gt; &quot;y&quot;<\/span>/);
  assert.match(html, /title="approve: &lt;b&gt;x&lt;\/b&gt; &quot;y&quot;"/);
});
