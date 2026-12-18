import type { SpecCard } from "@/api/types";
import { STAGE_BORDER, STAGES } from "@/lib/board";
import { formatStamp, plural } from "@/lib/format";
import { cn } from "@/lib/utils";
import { InlineCode } from "./parts/InlineCode";
import { useFold } from "./parts/useFold";

type Look = { dot: string; label: string };

// How a plan row looks for each state. An unknown state reads as waiting.
const SPEC_ROW: Record<string, Look> = {
  waiting: { dot: "bg-untested", label: "waiting" },
  building: { dot: "bg-attention", label: "building" },
  review: { dot: "bg-primary", label: "in review" },
  "needs-human": { dot: "bg-attention", label: "needs human" },
  merged: { dot: "bg-success", label: "merged" },
  cancelled: { dot: "bg-untested", label: "cancelled" },
};

function look(state: string): Look {
  return Object.hasOwn(SPEC_ROW, state) ? SPEC_ROW[state] : SPEC_ROW.waiting;
}

// One card for a spec and its plans, with plans where a job card has tasks.
export function SpecCardView({ spec }: { spec: SpecCard }) {
  const plans = spec.plans;
  const stage = STAGES.some((candidate) => candidate.key === spec.stage) ? spec.stage : "spec";
  const done = plans.filter((plan) => plan.state === "merged").length;
  const fold = useFold(stage !== "merged");
  const stamp = formatStamp(spec.stage_since);
  return (
    <article
      data-spec={spec.series_id}
      className={cn("rounded-lg border border-l-4 bg-card p-3", STAGE_BORDER[stage])}
    >
      <header className="flex flex-wrap items-baseline gap-2 text-xs text-muted-foreground">
        <span className="font-semibold text-foreground">{spec.series_id}</span>
        <span>Spec</span>
        <span className="whitespace-nowrap rounded-full border px-1.5">
          {plans.length} {plural(plans.length, "plan", "plans")}
        </span>
        {stamp ? (
          <time className="ml-auto" title="Last stage change">
            {stamp}
          </time>
        ) : null}
      </header>
      <p className="mt-1 font-semibold [overflow-wrap:anywhere]">
        {spec.title || `Spec ${spec.series_id}`}
      </p>
      <div className="mt-2 flex items-center gap-2 text-xs text-muted-foreground">
        <span
          role="img"
          aria-label={`${done} of ${plans.length} plans done`}
          className="flex h-1.5 flex-1 gap-0.5"
        >
          {plans.map((plan) => (
            <span key={plan.job_id} className={cn("flex-1 rounded-sm", look(plan.state).dot)} />
          ))}
        </span>
        <span>
          {done}/{plans.length} {plural(plans.length, "plan", "plans")} done
        </span>
      </div>
      <div className="mt-2">
        {spec.goal ? (
          <p className="text-muted-foreground">
            <InlineCode text={spec.goal} />
          </p>
        ) : null}
        <details open={fold.open} onToggle={fold.onToggle} className="mt-1">
          <summary className="cursor-pointer text-xs text-muted-foreground">
            Plans{" "}
            <span>
              {done}/{plans.length} done
            </span>
          </summary>
          <ol className="mt-1 grid gap-1">
            {plans.map((plan) => {
              const row = look(plan.state);
              return (
                <li key={plan.job_id} className="flex items-baseline gap-2">
                  <span
                    aria-hidden="true"
                    className={cn("size-2 shrink-0 rounded-full", row.dot)}
                  />
                  <span className="flex-1">
                    <span className="text-muted-foreground">Plan {plan.index}</span>
                    {plan.title ? (
                      <>
                        {" "}
                        <InlineCode text={plan.title} />
                      </>
                    ) : null}
                  </span>
                  <span className="text-xs text-muted-foreground">{row.label}</span>
                </li>
              );
            })}
          </ol>
        </details>
      </div>
    </article>
  );
}
