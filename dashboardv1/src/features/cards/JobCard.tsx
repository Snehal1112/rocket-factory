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
import { roundPips, STAGES } from "@/lib/board";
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
import { CARD, CHIP, FEATURE, HEAD, JOB_DATE, JOB_ID, META, STAGE_CARD } from "./parts/styles";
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
  onCost: (jobId: string) => void;
  onChanges: (jobId: string) => void;
};

const CHIP_STAGES = ["review", "approve", "needs-human", "merged"];
const ACTION_LABEL: Record<Action, string> = {
  retry: "Retry",
  approve: "Approve",
  rework: "Rework",
  cancel: "Cancel",
};
const PARK_CHIP = {
  "chip-changes": "border-destructive bg-destructive-wash text-destructive",
  "chip-warn": "border-attention bg-attention-wash text-attention",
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
    <div className="mt-[0.6rem] flex flex-wrap gap-[0.35rem]">
      {list.map((action) => {
        const { kind, label } =
          action === "approve" ? approveKind(job) : { kind: action, label: ACTION_LABEL[action] };
        return (
          <button
            key={action}
            type="button"
            onClick={() => onAction(kind, job)}
            className={cn(
              "cursor-pointer rounded-md border bg-muted px-[0.7rem] py-1 text-foreground hover:border-primary focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary",
              action === "cancel" && "ml-auto text-destructive",
            )}
          >
            {label}
          </button>
        );
      })}
    </div>
  );
}

// The reason of a parked job, in the attention colour.
const REASON = "mt-[0.65rem] mb-[0.3rem] font-medium text-attention";

function ParkLines({ job }: { job: Job }) {
  const reason = job.reason || "needs a human";
  const summary = (job.park_summary ?? "").trim();
  if (summary === "") return <p className={REASON}>{reason}</p>;
  return (
    <>
      <p className={cn(REASON, "font-semibold")}>{summary}</p>
      {summary !== reason ? <p className="mb-[0.3rem] text-muted-foreground">{reason}</p> : null}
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
          className={cn("mt-[0.65rem] inline-block", CHIP, PARK_CHIP[parkKindClass(job.park_kind)])}
        >
          {parkKindLabel(job.park_kind)}
        </span>
      ) : null}
      <ParkLines job={job} />
      {job.has_park ? (
        <p className="mb-[0.45rem]">
          <Button type="button" size="xs" variant="outline" onClick={() => onPark(job.id)}>
            See what went wrong
          </Button>
        </p>
      ) : null}
      {notice ? <p className="mt-1 text-attention">{notice}</p> : null}
      <p className="m-0 grid gap-[0.3rem] [&>button]:block">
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
export function JobCard({ job, now, specs, onAction, onPark, onCost, onChanges }: Props) {
  const stage = STAGES.find((candidate) => candidate.key === job.stage) ?? STAGES[0];
  const machineWait = (job.machine_wait ?? "").trim();
  const showAge = job.stage !== "merged" && job.stage !== "needs-human";
  // A plan that has not started has no time or tokens yet, so those parts stay out.
  const started = job.stage !== "spec";
  // The gate strip shows the review state, so a job with a record has no review chips.
  const hasGates = (job.gates?.list.length ?? 0) > 0;
  return (
    <article data-job={job.id} className={cn(CARD, STAGE_CARD[stage.key])}>
      <header className={HEAD}>
        <span className={JOB_ID}>{job.id}</span>
        <span
          className={cn(
            "font-medium",
            stage.key === "spec" ? "text-muted-foreground" : "text-(--stage)",
          )}
        >
          {stage.title}
        </span>
        <Chips job={job} specs={specs} />
        <time className={JOB_DATE} title="Last stage change">
          {formatStamp(job.stage_since) || job.created}
        </time>
      </header>
      <p className={FEATURE}>{job.feature}</p>
      <GateStrip job={job} />
      <ProgressBar job={job} />
      <div className={META}>
        <span className="inline-flex items-center gap-[0.45rem]" title="builder rounds used">
          <span aria-hidden="true" className="inline-flex gap-[3px]">
            {roundPips(job.round).map((on, index) => (
              <span
                // Pips have no id and never reorder.
                // biome-ignore lint/suspicious/noArrayIndexKey: the list is static.
                key={index}
                data-pip={on ? "on" : "off"}
                className={cn("h-1 w-3.5 rounded-[2px]", on ? "bg-attention" : "bg-untested")}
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
      {started ? (
        <p className="mt-[0.45rem] flex gap-[0.35rem]">
          <Button
            type="button"
            size="xs"
            variant="outline"
            aria-label={`Cost of job ${job.id}`}
            onClick={() => onCost(job.id)}
          >
            Cost
          </Button>
          {job.head ? (
            <Button
              type="button"
              size="xs"
              variant="outline"
              aria-label={`Changes of job ${job.id}`}
              onClick={() => onChanges(job.id)}
            >
              Changes
            </Button>
          ) : null}
        </p>
      ) : null}
      {CHIP_STAGES.includes(job.stage) && !hasGates ? <ReviewChips job={job} /> : null}
      {started ? <Agents agents={job.agents} now={now} merged={job.stage === "merged"} /> : null}
      {started ? <Facts job={job} /> : null}
      <SpecWarning job={job} />
      {job.stage === "needs-human" ? <Parked job={job} onPark={onPark} /> : null}
      {job.stage === "build" && machineWait !== "" ? (
        <p className={REASON}>waiting: {machineWait}</p>
      ) : null}
      {onAction ? <ActionRow job={job} onAction={onAction} /> : null}
    </article>
  );
}
