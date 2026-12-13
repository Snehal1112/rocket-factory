"use strict";

// Pure helpers for the project tabs, the New job form and the job actions. No DOM access here.
(function (root) {
  const ESCAPES = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
  const MODEL = /^[A-Za-z0-9._-]{1,64}$/;
  const SLUG = /^[a-z0-9][a-z0-9-]{0,63}$/;
  const NOTE_MAX = 200;

  function escapeHtml(value) {
    return String(value === null || value === undefined ? "" : value).replace(/[&<>"']/g, (char) => ESCAPES[char]);
  }

  function byName(list) {
    return (Array.isArray(list) ? list.slice() : []).sort((a, b) => String(a.name).localeCompare(String(b.name)));
  }

  function renderProjectTabs(list, selected) {
    const items = byName(list);
    if (items.length === 0) return "";
    const tabs = items
      .map((project) => {
        const disabled = project.status === "disabled";
        const busy = project.status === "busy";
        const classes = `tab${disabled ? " tab-disabled" : ""}${busy ? " tab-busy" : ""}`;
        const reason = project.reason ? ` title="${escapeHtml(project.reason)}"` : "";
        const flag = disabled ? ` <span class="tab-flag">disabled: ${escapeHtml(project.reason || "cannot take work")}</span>` : busy ? ` <span class="tab-flag">busy</span>` : "";
        const on = project.name === selected;
        return (
          `<button type="button" role="tab" class="${classes}" data-project="${escapeHtml(project.name)}"` +
          ` aria-selected="${on ? "true" : "false"}"${reason}>${escapeHtml(project.name)}${flag}</button>`
        );
      })
      .join("");
    return `<div class="tabs" role="tablist" aria-label="Projects">${tabs}</div>`;
  }

  // Keeps the current choice while it still exists, else the first project that can take work.
  function selectProject(list, current) {
    const items = byName(list);
    if (items.length === 0) return null;
    if (current && items.some((project) => project.name === current)) return current;
    const usable = items.find((project) => project.status !== "disabled");
    return (usable || items[0]).name;
  }

  function renderProjectNote(project) {
    if (!project || project.status !== "disabled") return "";
    return `<p class="warning">${escapeHtml(project.name)} cannot take work: ${escapeHtml(project.reason || "no reason given")}</p>`;
  }

  function isSafeId(id) {
    return typeof id === "string" && /^[0-9]{1,12}$/.test(id);
  }

  function absolutePath(value) {
    return value.startsWith("/") && !value.split("/").includes("..");
  }

  // Returns the request body, or { error } with a message for the user.
  function buildCreateBody(form) {
    const spec = String(form.spec || "").trim();
    const plans = String(form.plans || "").trim();
    const model = String(form.model || "").trim();
    const slug = String(form.slug || "").trim();
    if (!spec) return { error: "Enter the spec path." };
    if (!plans) return { error: "Enter the plans folder." };
    if (!absolutePath(spec)) return { error: "The spec path must be absolute and hold no '..'." };
    if (!absolutePath(plans)) return { error: "The plans folder must be absolute and hold no '..'." };
    if (model && !MODEL.test(model)) return { error: "The model may only use letters, digits, '.', '_' and '-' (64 at most)." };
    if (slug && !SLUG.test(slug)) return { error: "The slug uses lowercase letters, digits and '-', starts with a letter or digit (64 at most)." };
    const body = { spec, plans };
    if (model) body.model = model;
    if (slug) body.slug = slug;
    body.run = form.run !== false;
    body.series = form.series !== false;
    if (form.oneJob === true) body.one_job = true;
    return body;
  }

  function buildReworkBody(note) {
    const text = String(note || "").trim();
    if (!text) return { error: "Write a note for the builder." };
    if (/[\r\n]/.test(text)) return { error: "The note must be one line." };
    if (text.length > NOTE_MAX) return { error: `The note is ${text.length} characters, ${NOTE_MAX} at most.` };
    return { note: text };
  }

  function buildWaiveBody(reason) {
    const text = String(reason || "").trim();
    if (!text) return { error: "Write the reason for merging with open blockers." };
    if (/[\r\n]/.test(text)) return { error: "The reason must be one line." };
    if (text.length > NOTE_MAX) return { error: `The reason is ${text.length} characters, ${NOTE_MAX} at most.` };
    return { waive_reason: text };
  }

  // The approve body for failed checks. Open blockers also send the same reason as the waiver.
  function buildOverrideBody(reason, blockersOpen) {
    const text = String(reason || "").trim();
    if (!text) return { error: "Enter a reason to approve this job." };
    if (/[\r\n]/.test(text)) return { error: "The reason must be one line." };
    if (text.length > NOTE_MAX) return { error: `The reason is ${text.length} characters, ${NOTE_MAX} at most.` };
    return blockersOpen ? { override_reason: text, waive_reason: text } : { override_reason: text };
  }

  function buildCancelBody(reason, force) {
    const body = {};
    const text = String(reason || "").trim();
    if (text) body.reason = text;
    if (force) body.force = true;
    return body;
  }

  // The cancel dialog title; a series plan with later plans says they are cancelled too.
  function cancelTitle(job) {
    const series = job && job.series;
    if (series && series.id && series.index < series.total) {
      return `Cancel job ${job.id} and the later plans of ${series.id}`;
    }
    return `Cancel job ${job.id}`;
  }

  // True when the job stopped on failed checks. Same rule as checksFailed in board.js, which this file does not load.
  function checksFailed(job) {
    return Boolean(job) && job.stage === "needs-human" && job.park_kind === "checks-failed";
  }

  function openChanges(job) {
    return Boolean(job && job.last_review && job.last_review.verdict === "changes");
  }

  const REVIEW_DONE = ["pass", "changes", "skipped"];

  // True when open changes wait on a review with no verdict, so no approve can merge the job. Same rule
  // as approveBlocked in board.js. An override accepts a review that did not finish.
  function approveBlocked(job) {
    const reviews = (job && job.reviews) || {};
    const missing = !REVIEW_DONE.includes(reviews.code) || ("security" in reviews && !REVIEW_DONE.includes(reviews.security));
    return openChanges(job) && missing && !checksFailed(job);
  }

  // The buttons a job card shows, in order. A blocked job has no approve button, and neither has a job
  // with nothing to merge. Failed checks add one, which asks for a reason.
  function jobActions(job) {
    const list = baseActions(job);
    if (approveBlocked(job) || (job && ["setup-failed", "builder-tampered"].includes(job.park_kind))) {
      return list.filter((name) => name !== "approve");
    }
    const at = list.indexOf("retry");
    if (checksFailed(job) && !list.includes("approve") && at >= 0) list.splice(at + 1, 0, "approve");
    return list;
  }

  // The text above the override dialog field: the reason the checks failed and what no review covered.
  function overrideWarning(job) {
    const reason = String((job && job.reason) || "The checks failed.").trim();
    const parts = [/[.!?:]$/.test(reason) ? reason : `${reason}.`];
    if (Object.values((job && job.reviews) || {}).some((state) => !REVIEW_DONE.includes(state))) {
      parts.push("The last fix was not reviewed.");
    }
    if (openChanges(job)) {
      const blockers = Number(job.last_review.blockers) || 0;
      parts.push(blockers === 1 ? "1 review blocker is still open." : `${blockers} review blockers are still open.`);
    }
    return parts.join(" ");
  }

  const DIALOG_TEXTS = {
    rework: { title: (id) => `Rework job ${id}`, label: "Note for the builder " },
    cancel: { title: (id, job) => (job ? cancelTitle(job) : `Cancel job ${id}`), label: "Reason (optional) " },
    waive: { title: (id) => `Approve job ${id} with open blockers`, label: "Why merge with open blockers? " },
    override: { title: (id) => `Approve job ${id} with failed checks`, label: "Why merge with failed checks? " },
  };

  // What the action dialog shows, or null for an action with no dialog. The job may be missing.
  function dialogView(action, id, job) {
    const texts = DIALOG_TEXTS[action];
    if (!texts) return null;
    const override = action === "override";
    return {
      title: texts.title(id, job),
      label: texts.label,
      submit: override ? "Approve anyway" : "Confirm",
      warning: override && job ? overrideWarning(job) : "",
      force: action === "cancel",
    };
  }

  // The request body of a dialog action, or { error }. An approve adds the commit it was opened on.
  function dialogBody(action, { note, force, blockers, head }) {
    let body;
    if (action === "rework") return buildReworkBody(note);
    if (action === "cancel") return buildCancelBody(note, force);
    if (action === "waive") body = buildWaiveBody(note);
    else if (action === "override") body = buildOverrideBody(note, blockers);
    else body = {};
    if (!body.error && typeof head === "string" && head !== "") body.head = head;
    return body;
  }

  function baseActions(job) {
    if (!job || job.cancelled === true) return [];
    if (job.stage === "needs-human" && job.park_resume === "build" && job.park_kind === "series-waiting") return ["retry", "cancel"];
    if (job.stage === "needs-human" && job.park_resume === "build") return ["retry", "rework", "cancel"];
    const resumable = job.stage === "needs-human" && typeof job.park_resume === "string" && job.park_resume !== "";
    // These kinds keep rework next to retry. It mirrors ParkKind::keeps_rework in crates/factory-core/src/park.rs.
    if (resumable && ["machine-waiting", "builder-stopped", "checks-failed", "setup-failed"].includes(job.park_kind)) return ["retry", "rework", "cancel"];
    if (resumable) return ["retry", "approve", "cancel"];
    if (job.stage === "needs-human") return ["approve", "rework", "cancel"];
    if (job.stage === "approve") return ["approve", "cancel"];
    if (job.stage === "merged") return [];
    return ["cancel"];
  }

  function errorText(data, status) {
    const error = data && data.error;
    if (error && typeof error.code === "string") return `${error.code}: ${error.message || ""}`.trim();
    return `HTTP ${status}`;
  }

  // A reply belongs to the project its request was made for. After a tab switch it is dropped.
  function acceptReply(startedFor, selected) {
    return startedFor === selected;
  }

  // The API path of a job action, built from the project the button carries. Null for unsafe parts.
  function jobPathFor(project, id, action) {
    if (typeof project !== "string" || !/^[A-Za-z0-9._-]{1,64}$/.test(project) || project === "." || project === "..") return null;
    if (!isSafeId(id)) return null;
    if (action !== "approve" && action !== "retry" && action !== "rework" && action !== "cancel") return null;
    return `api/projects/${encodeURIComponent(project)}/jobs/${id}/${action}`;
  }

  function count(value) {
    return String(Math.floor(value)).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  }

  // "2026-10-18 00:00 UTC" from an RFC 3339 time, or "" when it is not a time.
  function utcText(value) {
    if (typeof value !== "string") return "";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return "";
    return `${date.toISOString().slice(0, 16).replace("T", " ")} UTC`;
  }

  // The daily budget strip from a /api/usage reply. Global: it never depends on the selected project.
  // The text is built from numbers and fixed words only, so it is safe to show with textContent.
  function budgetStrip(usage) {
    const none = { text: "", level: "none" };
    const budget = usage && usage.dailyBudget;
    if (!budget || typeof budget !== "object") return none;
    const { limit, used } = budget;
    if (typeof limit !== "number" || typeof used !== "number") return none;
    if (!Number.isFinite(limit) || !Number.isFinite(used) || limit <= 0 || used < 0) return none;
    const percent = Math.floor((used * 100) / limit);
    const reset = utcText(budget.resetsAt);
    const until = reset ? ` until ${reset}` : "";
    if (used >= limit) {
      return { text: `Daily budget used up: ${count(used)} of ${count(limit)} tokens. New runs are waiting${until}.`, level: "stop" };
    }
    const level = used * 100 >= limit * 80 ? "warn" : "ok";
    const resets = reset ? `, resets ${reset}` : "";
    return { text: `Daily budget: ${count(used)} of ${count(limit)} tokens used (${percent}%)${resets}.`, level };
  }

  // A version is shown only when it looks like one, so a strange reply never reaches the header.
  function versionText(value) {
    return typeof value === "string" && /^[0-9A-Za-z.+-]{1,32}$/.test(value) ? value : null;
  }

  // The header version from a /api/version reply. The text names the version that runs the jobs:
  // factoryd's in home mode, else the dashboard's. The title lists every version and why one is missing.
  function versionLabel(reply) {
    const none = { text: "", title: "", warn: false };
    if (!reply || typeof reply !== "object") return none;
    const dashboard = versionText(reply.dashboard);
    if (!dashboard) return none;
    const factoryd = versionText(reply.factoryd);
    const factory = versionText(reply.factory);
    const parts = [`dashboard ${dashboard}`];
    if (factoryd) parts.push(`factoryd ${factoryd}`);
    if (factory) parts.push(`factory ${factory}`);
    const known = [dashboard, factoryd, factory].filter(Boolean);
    const warn = known.some((v) => v !== known[0]);
    const notes = [];
    if (warn) notes.push("The versions differ. Restart factoryd and the dashboard after an update.");
    if (typeof reply.factoryError === "string") notes.push(`factory: ${reply.factoryError}`);
    if (typeof reply.apiError === "string") notes.push(reply.apiError);
    const title = [parts.join(", "), ...notes].join("\n");
    return { text: `v${factoryd || dashboard}`, title, warn };
  }

  const api = {
    versionLabel,
    budgetStrip,
    acceptReply,
    jobPathFor,
    renderProjectTabs,
    renderProjectNote,
    selectProject,
    isSafeId,
    buildCreateBody,
    buildReworkBody,
    buildWaiveBody,
    buildOverrideBody,
    overrideWarning,
    dialogView,
    dialogBody,
    checksFailed,
    openChanges,
    buildCancelBody,
    cancelTitle,
    approveBlocked,
    jobActions,
    errorText,
  };

  if (typeof module !== "undefined" && module.exports) {
    module.exports = api;
  } else {
    root.FactoryProjects = api;
  }
})(typeof window !== "undefined" ? window : globalThis);
