import type { Job } from "@/api/types";

export type Action = "approve" | "rework" | "cancel" | "retry";

export type BodyError = { error: string };
export type Body = Record<string, string | boolean>;

export type CreateForm = {
  spec?: string;
  plans?: string;
  model?: string;
  slug?: string;
  run?: boolean;
  series?: boolean;
  oneJob?: boolean;
};

export type DialogView = {
  title: string;
  label: string;
  submit: string;
  warning: string;
  force: boolean;
};

const MODEL = /^[A-Za-z0-9._-]{1,64}$/;
const SLUG = /^[a-z0-9][a-z0-9-]{0,63}$/;
const NOTE_MAX = 200;
const REVIEW_DONE = ["pass", "changes", "skipped"];
const NOTHING_TO_MERGE = ["setup-failed", "builder-tampered"];
// These kinds keep rework next to retry. It mirrors ParkKind::keeps_rework in
// crates/factory-core/src/park.rs.
const KEEPS_REWORK = ["machine-waiting", "builder-stopped", "checks-failed", "setup-failed"];

function keepsRework(job: Job): boolean {
  return job.park_kind !== undefined && KEEPS_REWORK.includes(job.park_kind);
}

// True when the job stopped on failed checks. Approve then needs an override reason.
export function checksFailed(job: Job): boolean {
  return job.stage === "needs-human" && job.park_kind === "checks-failed";
}

// True when the latest review asked for changes. Approve then needs a waiver reason.
export function openChanges(job: Job): boolean {
  return job.last_review?.verdict === "changes";
}

// True when the code review, or the security review when the job has one, has no verdict.
export function reviewMissing(job: Job): boolean {
  const { reviews } = job;
  const done = (state: string | undefined) => state !== undefined && REVIEW_DONE.includes(state);
  return !done(reviews.code) || ("security" in reviews && !done(reviews.security));
}

// The kinds with nothing to merge: no approve of any kind is offered.
export function nothingToMerge(job: Job): boolean {
  return job.park_kind !== undefined && NOTHING_TO_MERGE.includes(job.park_kind);
}

// True when open changes wait on a review with no verdict. Only an override accepts such a job.
export function approveBlocked(job: Job): boolean {
  return openChanges(job) && reviewMissing(job) && !checksFailed(job);
}

// The approve command to show, or "" when the job has none.
export function approveCommand(job: Job): string {
  if (approveBlocked(job) || nothingToMerge(job)) return "";
  if (checksFailed(job)) {
    const waive = openChanges(job) ? ' --waive "<reason>"' : "";
    return `factory approve ${job.id} --override "<reason>"${waive}`;
  }
  if (openChanges(job)) return `factory approve ${job.id} --waive "<reason>"`;
  return reviewMissing(job)
    ? `factory approve ${job.id} --without-review`
    : `factory approve ${job.id}`;
}

// The approve chip beside retry. A park that resumes at build, or a failed check, offers rework
// instead.
export function retryApprove(job: Job): string {
  return job.park_resume === "build" && !checksFailed(job) ? "" : approveCommand(job);
}

// The rework chip beside retry, or "". Series-waiting has no work to redo.
export function retryRework(job: Job): string {
  const open =
    (job.park_resume === "build" && job.park_kind !== "series-waiting") || keepsRework(job);
  return open ? `factory rework ${job.id} <note>` : "";
}

// True when a retry can resume the parked job. A cancelled job has none.
export function canRetry(job: Job): boolean {
  return job.cancelled !== true && typeof job.park_resume === "string" && job.park_resume !== "";
}

// The sentence under a needs-human card with open changes.
export function changesNotice(job: Job): string {
  const count = job.last_review?.blockers ?? 0;
  return `The review asked for changes (${count} ${count === 1 ? "blocker" : "blockers"}).`;
}

function baseActions(job: Job): Action[] {
  if (job.cancelled === true) return [];
  const parked = job.stage === "needs-human";
  if (parked && job.park_resume === "build" && job.park_kind === "series-waiting") {
    return ["retry", "cancel"];
  }
  if (parked && job.park_resume === "build") return ["retry", "rework", "cancel"];
  const resumable = parked && typeof job.park_resume === "string" && job.park_resume !== "";
  if (resumable && keepsRework(job)) {
    return ["retry", "rework", "cancel"];
  }
  if (resumable) return ["retry", "approve", "cancel"];
  if (parked) return ["approve", "rework", "cancel"];
  if (job.stage === "approve") return ["approve", "cancel"];
  if (job.stage === "merged") return [];
  return ["cancel"];
}

// The buttons a job card shows, in order. A blocked job has no approve button, and neither has a
// job with nothing to merge. Failed checks add one, which asks for a reason.
export function jobActions(job: Job): Action[] {
  const list = baseActions(job);
  if (approveBlocked(job) || nothingToMerge(job)) return list.filter((name) => name !== "approve");
  const at = list.indexOf("retry");
  if (checksFailed(job) && !list.includes("approve") && at >= 0) list.splice(at + 1, 0, "approve");
  return list;
}

function absolutePath(value: string): boolean {
  return value.startsWith("/") && !value.split("/").includes("..");
}

// Returns the request body, or { error } with a message for the user.
export function buildCreateBody(form: CreateForm): Body | BodyError {
  const spec = (form.spec ?? "").trim();
  const plans = (form.plans ?? "").trim();
  const model = (form.model ?? "").trim();
  const slug = (form.slug ?? "").trim();
  if (!spec) return { error: "Enter the spec path." };
  if (!plans) return { error: "Enter the plans folder." };
  if (!absolutePath(spec)) return { error: "The spec path must be absolute and hold no '..'." };
  if (!absolutePath(plans)) return { error: "The plans folder must be absolute and hold no '..'." };
  if (model && !MODEL.test(model)) {
    return { error: "The model may only use letters, digits, '.', '_' and '-' (64 at most)." };
  }
  if (slug && !SLUG.test(slug)) {
    return {
      error:
        "The slug uses lowercase letters, digits and '-', starts with a letter or digit (64 at most).",
    };
  }
  const body: Body = { spec, plans };
  if (model) body.model = model;
  if (slug) body.slug = slug;
  body.run = form.run !== false;
  body.series = form.series !== false;
  if (form.oneJob === true) body.one_job = true;
  return body;
}

// A trimmed one-line text of at most 200 characters, or an error for the user.
function oneLine(
  value: string | undefined,
  empty: string,
  noun: string,
): { text: string } | BodyError {
  const text = (value ?? "").trim();
  if (!text) return { error: empty };
  if (/[\r\n]/.test(text)) return { error: `The ${noun} must be one line.` };
  if (text.length > NOTE_MAX) {
    return { error: `The ${noun} is ${text.length} characters, ${NOTE_MAX} at most.` };
  }
  return { text };
}

export function buildReworkBody(note: string | undefined): Body | BodyError {
  const line = oneLine(note, "Write a note for the builder.", "note");
  return "error" in line ? line : { note: line.text };
}

export function buildWaiveBody(reason: string | undefined): Body | BodyError {
  const line = oneLine(reason, "Write the reason for merging with open blockers.", "reason");
  return "error" in line ? line : { waive_reason: line.text };
}

// The approve body for failed checks. Open blockers also send the same reason as the waiver.
export function buildOverrideBody(
  reason: string | undefined,
  blockersOpen: boolean,
): Body | BodyError {
  const line = oneLine(reason, "Enter a reason to approve this job.", "reason");
  if ("error" in line) return line;
  return blockersOpen
    ? { override_reason: line.text, waive_reason: line.text }
    : { override_reason: line.text };
}

export function buildCancelBody(reason: string | undefined, force: boolean | undefined): Body {
  const body: Body = {};
  const text = (reason ?? "").trim();
  if (text) body.reason = text;
  if (force) body.force = true;
  return body;
}

// The cancel dialog title. A series plan with later plans says they are cancelled too.
export function cancelTitle(job: Job): string {
  const { series } = job;
  if (series?.id && series.index < series.total) {
    return `Cancel job ${job.id} and the later plans of ${series.id}`;
  }
  return `Cancel job ${job.id}`;
}

// The text above the override dialog field: why the checks failed and what no review covered.
export function overrideWarning(job: Job): string {
  const reason = (job.reason ?? "").trim() || "The checks failed.";
  const parts = [/[.!?:]$/.test(reason) ? reason : `${reason}.`];
  if (Object.values(job.reviews).some((state) => !REVIEW_DONE.includes(state))) {
    parts.push("The last fix was not reviewed.");
  }
  if (job.last_review && openChanges(job)) {
    const blockers = job.last_review.blockers;
    parts.push(
      blockers === 1
        ? "1 review blocker is still open."
        : `${blockers} review blockers are still open.`,
    );
  }
  return parts.join(" ");
}

const DIALOG_TEXTS: Record<string, { title: (id: string, job?: Job) => string; label: string }> = {
  rework: { title: (id) => `Rework job ${id}`, label: "Note for the builder " },
  cancel: {
    title: (id, job) => (job ? cancelTitle(job) : `Cancel job ${id}`),
    label: "Reason (optional) ",
  },
  waive: {
    title: (id) => `Approve job ${id} with open blockers`,
    label: "Why merge with open blockers? ",
  },
  override: {
    title: (id) => `Approve job ${id} with failed checks`,
    label: "Why merge with failed checks? ",
  },
};

// What the action dialog shows, or null for an action with no dialog. The job may be missing.
export function dialogView(action: string, id: string, job: Job | undefined): DialogView | null {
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

export type DialogInput = {
  note?: string;
  force?: boolean;
  blockers?: boolean;
  head?: string | null;
};

// The request body of a dialog action, or { error }. An approve adds the commit it was opened on
// and never sends without_review.
export function dialogBody(action: string, input: DialogInput): Body | BodyError {
  const { note, force, blockers, head } = input;
  if (action === "rework") return buildReworkBody(note);
  if (action === "cancel") return buildCancelBody(note, force);
  let body: Body | BodyError = {};
  if (action === "waive") body = buildWaiveBody(note);
  else if (action === "override") body = buildOverrideBody(note, blockers === true);
  if (!("error" in body) && typeof head === "string" && head !== "") body.head = head;
  return body;
}

// True for a project name that is safe in an API path: no dot segments, no slash.
export function isSafeProject(project: string | null): project is string {
  return typeof project === "string" && MODEL.test(project) && project !== "." && project !== "..";
}

// The API path of a job action, built from the project the button carries. Null for unsafe parts.
export function jobPathFor(project: string | null, id: string, action: string): string | null {
  if (!isSafeProject(project)) return null;
  if (!/^[0-9]{1,12}$/.test(id)) return null;
  if (!["approve", "retry", "rework", "cancel"].includes(action)) return null;
  return `api/projects/${encodeURIComponent(project)}/jobs/${id}/${action}`;
}
