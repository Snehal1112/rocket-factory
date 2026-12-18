import type { Job, SpecCard } from "@/api/types";
import type { DialogKind } from "@/features/actions/ActionDialog";
import type { DirectKind } from "@/features/actions/useDirectAction";
import { CopyChip } from "@/features/commands/CopyChip";
import {
  type Action,
  approveCommand,
  canRetry,
  changesNotice,
  checksFailed,
  jobActions,
  openChanges,
  retryApprove,
  retryRework,
  reviewMissing,
} from "@/lib/actions";
import { roundPips, STAGE_BORDER, STAGES } from "@/lib/board";
import { formatAge, formatStamp } from "@/lib/format";
import { parkKindClass, parkKindLabel } from "@/lib/park";
import { cn } from "@/lib/utils";
import { Button } from "@/ui/button";
import { Agents } from "./parts/Agents";
import { Chips } from "./parts/Chips";
import { Durations } from "./parts/Durations";
import { Estimate } from "./parts/Estimate";
import { Facts } from "./parts/Facts";
import { GateStrip } from "./parts/GateStrip";
import { ReviewChips } from "./parts/ReviewChips";
import { SpecWarning } from "./parts/SpecWarning";
import { ProgressBar, TaskList } from "./parts/TaskList";
import { TokenBar } from "./parts/TokenBar";

export type CardAction = DirectKind | DialogKind;

type Props = {
  job: Job;
  // The specs of the board, to name the spec of a series job.
  specs?: SpecCard[];
  // The time of the board reply, for agent spans.
  now: number;
  // Without it the card has no buttons, as in a single-project root view.
  onAction?: (action: CardAction, job: Job) => void;
  onPark: (jobId: string) => void;
};

const CHIP_STAGES = ["review", "approve", "needs-human", "merged"];
const ACTION_LABEL: Record<Action, string> = {
  retry: "Retry",
  approve: "Approve",
  rework: "Rework",
  cancel: "Cancel",
};
const PARK_CHIP = {
  "chip-changes": "bg-destructive-wash text-destructive",
  "chip-warn": "bg-attention-wash text-attention",
};

// Failed checks need an override reason and open changes a waiver, so approve is not one action.
function approveKind(job: Job): { kind: CardAction; label: string } {
  if (checksFailed(job)) return { kind: "override", label: "Approve anyway" };
  return { kind: openChanges(job) ? "waive" : "approve", label: ACTION_LABEL.approve };
}

function ActionRow({ job, onAction }: { job: Job; onAction: NonNullable<Props["onAction"]> }) {
  const list = jobActions(job);
  if (list.length === 0) return null;
  return (
    <div className="mt-3 flex flex-wrap gap-2">
      {list.map((action) => {
        const { kind, label } =
          action === "approve" ? approveKind(job) : { kind: action, label: ACTION_LABEL[action] };
        return (
          <Button
            key={action}
            type="button"
            size="xs"
            variant={action === "cancel" ? "outline" : "default"}
            onClick={() => onAction(kind, job)}
          >
            {label}
          </Button>
        );
      })}
    </div>
  );
}

function ParkLines({ job }: { job: Job }) {
  const reason = job.reason || "needs a human";
  const summary = (job.park_summary ?? "").trim();
  if (summary === "") return <p className="mt-1 [overflow-wrap:anywhere]">{reason}</p>;
  return (
    <>
      <p className="mt-1 font-semibold [overflow-wrap:anywhere]">{summary}</p>
      {summary !== reason ? (
        <p className="text-muted-foreground [overflow-wrap:anywhere]">{reason}</p>
      ) : null}
    </>
  );
}

function reviewNotice(job: Job): string | null {
  if (openChanges(job)) return changesNotice(job);
  if (!reviewMissing(job)) return null;
  return Object.values(job.reviews).includes("failed")
    ? "The review did not finish."
    : "The review has not run.";
}

// What a parked job says and the commands that move it on.
function Parked({ job, onPark }: Pick<Props, "job" | "onPark">) {
  const notice = reviewNotice(job);
  return (
    <>
      {job.park_kind ? (
        <span
          className={cn(
            "mt-2 inline-block rounded-full px-2 py-0.5 text-xs",
            PARK_CHIP[parkKindClass(job.park_kind)],
          )}
        >
          {parkKindLabel(job.park_kind)}
        </span>
      ) : null}
      <ParkLines job={job} />
      {job.has_park ? (
        <p className="mt-1">
          <Button type="button" size="xs" variant="outline" onClick={() => onPark(job.id)}>
            See what went wrong
          </Button>
        </p>
      ) : null}
      {notice ? <p className="mt-1 text-attention">{notice}</p> : null}
      <p className="mt-2 flex flex-wrap gap-1.5">
        {canRetry(job) ? (
          <>
            <CopyChip command={`factory retry ${job.id}`} />
            <CopyChip command={retryApprove(job)} />
            <CopyChip command={retryRework(job)} />
          </>
        ) : (
          <>
            <CopyChip command={approveCommand(job)} />
            <CopyChip command={`factory rework ${job.id} <note>`} />
          </>
        )}
        <CopyChip command={`factory cancel ${job.id}`} />
      </p>
    </>
  );
}

// One job on the board.
export function JobCard({ job, now, specs, onAction, onPark }: Props) {
  const stage = STAGES.find((candidate) => candidate.key === job.stage) ?? STAGES[0];
  const machineWait = (job.machine_wait ?? "").trim();
  const showAge = job.stage !== "merged" && job.stage !== "needs-human";
  // A plan that has not started has no time or tokens yet, so those parts stay out.
  const started = job.stage !== "spec";
  // The gate strip shows the review state, so a job with a record has no review chips.
  const hasGates = (job.gates?.list.length ?? 0) > 0;
  return (
    <article
      data-job={job.id}
      className={cn("rounded-lg border border-l-4 bg-card p-3", STAGE_BORDER[stage.key])}
    >
      <header className="flex flex-wrap items-baseline gap-2 text-xs text-muted-foreground">
        <span className="font-semibold text-foreground">{job.id}</span>
        <span>{stage.title}</span>
        <Chips job={job} specs={specs} />
        <time className="ml-auto" title="Last stage change">
          {formatStamp(job.stage_since) || job.created}
        </time>
      </header>
      <p className="mt-1 font-semibold [overflow-wrap:anywhere]">{job.feature}</p>
      <GateStrip job={job} />
      <ProgressBar job={job} />
      <div className="mt-2 flex flex-wrap items-center gap-3 text-xs text-muted-foreground">
        <span className="flex items-center gap-1.5" title="builder rounds used">
          <span aria-hidden="true" className="flex gap-0.5">
            {roundPips(job.round).map((on, index) => (
              <span
                // Pips have no id and never reorder.
                // biome-ignore lint/suspicious/noArrayIndexKey: the list is static.
                key={index}
                data-pip={on ? "on" : "off"}
                className={cn("size-1.5 rounded-full", on ? "bg-primary" : "bg-untested")}
              />
            ))}
          </span>
          round {job.round}
        </span>
        {showAge ? <span>{formatAge(job.seconds_in_stage)} in stage</span> : null}
      </div>
      <TaskList job={job} />
      <Estimate job={job} />
      {started ? <Durations job={job} /> : null}
      {started ? <TokenBar job={job} /> : null}
      {CHIP_STAGES.includes(job.stage) && !hasGates ? <ReviewChips job={job} /> : null}
      {started ? <Agents agents={job.agents} now={now} merged={job.stage === "merged"} /> : null}
      {started ? <Facts job={job} /> : null}
      <SpecWarning job={job} />
      {job.stage === "needs-human" ? <Parked job={job} onPark={onPark} /> : null}
      {job.stage === "build" && machineWait !== "" ? (
        <p className="mt-2 text-attention">waiting: {machineWait}</p>
      ) : null}
      {onAction ? <ActionRow job={job} onAction={onAction} /> : null}
    </article>
  );
}
