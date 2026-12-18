import type { Job } from "@/api/types";
import {
  type Gate,
  type GateState,
  gateGroups,
  gateLabel,
  gateState,
  gateSummary,
  gateTitle,
} from "@/lib/gates";
import { cn } from "@/lib/utils";
import { useFold } from "./useFold";

const MARK_CLASS: Record<GateState, string> = {
  pass: "bg-success",
  fail: "bg-destructive",
  note: "bg-attention",
  waived: "bg-attention",
  skipped: "border-[1.5px] border-dashed border-muted-foreground",
  running: "animate-pulse bg-primary",
  waiting: "animate-pulse bg-primary",
  interrupted: "bg-muted-foreground opacity-35",
  "not-reached": "bg-muted-foreground opacity-35",
};

function Mark({ gate, title }: { gate: Gate; title?: string }) {
  const state = gateState(gate);
  return (
    <i
      data-gate={gate.gate}
      data-state={state}
      title={title}
      className={cn("box-border inline-block size-2.5 flex-none rounded-[3px]", MARK_CLASS[state])}
    />
  );
}

// The strip of gate marks, grouped by stage, with the gate list under it. A parked job opens the list.
export function GateStrip({ job }: { job: Job }) {
  const groups = gateGroups(job);
  const parked = job.stage === "needs-human";
  const fold = useFold(parked);
  if (groups.length === 0) return null;
  const stopped = job.gates?.stopped_at;
  const summary = gateSummary(job);
  const reason = job.park_summary?.trim() || job.reason || "";
  return (
    <details open={fold.open} onToggle={fold.onToggle} className="mt-[9px]">
      <summary
        aria-label={`Gates of job ${job.id}: ${summary}`}
        className="flex min-h-11 cursor-pointer flex-wrap items-end gap-x-[11px] gap-y-[7px] rounded-md border border-transparent px-[7px] py-1.5 hover:border-border hover:bg-muted [&::-webkit-details-marker]:hidden"
      >
        {groups.map((group) => (
          <span key={group.name} className="flex flex-col gap-[3px]">
            <b className="font-medium text-[9.5px] text-muted-foreground uppercase tracking-wide">
              {group.name}
            </b>
            <span className="flex gap-[3px]">
              {group.gates.map((gate) => (
                <Mark key={gate.gate} gate={gate} title={gateTitle(gate)} />
              ))}
            </span>
          </span>
        ))}
        <span
          className={cn(
            "ml-auto whitespace-nowrap text-[11px] text-muted-foreground",
            parked && stopped && "font-semibold text-destructive",
          )}
        >
          {summary}
        </span>
      </summary>
      <div className="mt-1.5 rounded-md border px-2.5 py-2 text-[11.5px]">
        {groups.map((group) => (
          <section key={group.name}>
            <h4 className="mt-[7px] mb-0.5 font-medium text-[9.5px] text-muted-foreground uppercase tracking-wide first:mt-0">
              {group.name}
            </h4>
            <ul>
              {group.gates.map((gate) => {
                const state = gateState(gate);
                const hit = parked && gate.gate === stopped;
                return (
                  <li
                    key={gate.gate}
                    data-row={gate.gate}
                    className="flex min-h-[19px] flex-wrap items-center gap-2"
                  >
                    <Mark gate={gate} />
                    <span
                      className={cn(
                        "w-24 flex-none",
                        hit && "font-semibold text-destructive",
                        state === "not-reached" && "text-muted-foreground",
                      )}
                    >
                      {gateLabel(gate.gate)}
                    </span>
                    <span className="min-w-0 flex-1 text-right text-muted-foreground [overflow-wrap:anywhere]">
                      {gate.detail}
                      {gate.history ? ` (${gate.history})` : ""}
                    </span>
                    {hit && reason ? (
                      <p className="mt-0.5 mb-1 ml-4.5 basis-full border-destructive border-l-2 bg-destructive-wash px-2 py-1.5 text-[11px]">
                        {reason}
                      </p>
                    ) : null}
                  </li>
                );
              })}
            </ul>
          </section>
        ))}
      </div>
    </details>
  );
}
