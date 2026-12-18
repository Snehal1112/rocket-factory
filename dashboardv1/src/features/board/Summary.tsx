import type { ReactNode } from "react";
import type { Job, StateView } from "@/api/types";
import { approveCommand, canRetry, retryApprove } from "@/lib/actions";
import { STAGES } from "@/lib/board";
import { plural } from "@/lib/format";
import { cn } from "@/lib/utils";
import { CopyChip } from "../commands/CopyChip";

const SHOWN_JOBS = 3;
const TONE_CLASS = {
  idle: "border-border",
  running: "border-primary bg-primary-wash",
  attention: "border-attention bg-attention-wash",
};

type Tone = keyof typeof TONE_CLASS;

function Code({ children }: { children: ReactNode }) {
  return <code className="rounded bg-muted px-1">{children}</code>;
}

function JobActions({ job }: { job: Job }) {
  // A cancelled job can be neither approved nor reworked, only cleaned up.
  if (job.cancelled === true) return <CopyChip command={`factory cleanup ${job.id}`} />;
  if (canRetry(job)) {
    return (
      <>
        <CopyChip command={`factory retry ${job.id}`} />
        <CopyChip command={retryApprove(job)} />
      </>
    );
  }
  return (
    <>
      <CopyChip command={approveCommand(job)} />
      <CopyChip command={`factory rework ${job.id} <note>`} />
    </>
  );
}

function SummaryJob({ job }: { job: Job }) {
  return (
    <li className="flex flex-wrap items-center gap-x-3 gap-y-1">
      <span className="font-semibold">{job.id}</span>
      <span>{job.feature}</span>
      <span className="text-muted-foreground">{job.reason || "Needs a human"}</span>
      <span className="ml-auto flex flex-wrap gap-1.5">
        <JobActions job={job} />
      </span>
    </li>
  );
}

// The first thing on the page: does anything need the user right now?
export function Summary({ state }: { state: StateView }) {
  const { jobs, drafts } = state;
  const needs = jobs.filter((job) => job.stage === "needs-human");
  // Jobs parked at spec are plans that have not started, so they are not running.
  const waiting = jobs.filter((job) => job.stage === "spec").length;
  const active = jobs.filter(
    (job) =>
      job.stage !== "merged" &&
      job.stage !== "needs-human" &&
      job.stage !== "spec" &&
      STAGES.some((stage) => stage.key === job.stage),
  ).length;
  const merged = jobs.filter((job) => job.stage === "merged").length;
  const working = jobs.reduce(
    (total, job) => total + job.agents.filter((agent) => agent.status === "running").length,
    0,
  );
  const waitNote = waiting ? ` ${waiting} ${plural(waiting, "plan is", "plans are")} waiting.` : "";

  let tone: Tone = "idle";
  let title = "No jobs yet";
  let detail: ReactNode = (
    <>
      Start one with <Code>/factory &lt;feature&gt;</Code>.
    </>
  );
  if (needs.length) {
    tone = "attention";
    title = `${needs.length} ${plural(needs.length, "job needs", "jobs need")} you`;
    detail = active
      ? `${active} more ${plural(active, "job is", "jobs are")} still running.${waitNote}`
      : waiting
        ? waitNote.trim()
        : "Nothing else is running.";
  } else if (active) {
    tone = "running";
    title = `${active} ${plural(active, "job is", "jobs are")} in progress`;
    detail =
      (working
        ? `${working} ${plural(working, "agent is", "agents are")} working. Nothing needs you right now.`
        : "No agent is active at the moment. Nothing needs you right now.") + waitNote;
  } else if (waiting) {
    title = `${waiting} ${plural(waiting, "plan is", "plans are")} waiting`;
    detail = (
      <>
        Run the next plan with <Code>factory run &lt;id&gt;</Code>.
      </>
    );
  } else if (jobs.length) {
    title = "All caught up";
    detail = (
      <>
        {merged} {plural(merged, "job", "jobs")} merged. Start the next one with{" "}
        <Code>/factory &lt;feature&gt;</Code>.
      </>
    );
  }
  const stale = drafts.filter((draft) => draft.stale).length;
  const draftNote = drafts.length
    ? ` ${drafts.length} ${plural(drafts.length, "draft is", "drafts are")} in the Spec column${
        stale ? ` (${stale} stale).` : "."
      }`
    : "";
  return (
    <section className={cn("mt-4 rounded-lg border p-4", TONE_CLASS[tone])}>
      <h2 className="text-sm font-semibold">{title}</h2>
      <p className="text-muted-foreground">
        {detail}
        {draftNote}
      </p>
      {needs.length ? (
        <ul className="mt-2 grid gap-1.5">
          {needs.slice(0, SHOWN_JOBS).map((job) => (
            <SummaryJob key={job.id} job={job} />
          ))}
        </ul>
      ) : null}
    </section>
  );
}
