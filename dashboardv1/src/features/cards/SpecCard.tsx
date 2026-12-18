import type { SpecCard } from "@/api/types";
import { STAGES } from "@/lib/board";
import { formatStamp, plural } from "@/lib/format";
import { cn } from "@/lib/utils";
import { InlineCode } from "./parts/InlineCode";
import { CARD, FEATURE, HEAD, JOB_DATE, JOB_ID, SERIES, STAGE_CARD } from "./parts/styles";
import { Bar, type RowStatus, RowsBox, TaskRow } from "./parts/TaskList";
import { useFold } from "./parts/useFold";

// How a plan row looks for each state. An unknown state reads as waiting.
const SPEC_ROW: Record<string, { status: RowStatus; label: string }> = {
  waiting: { status: "pending", label: "waiting" },
  building: { status: "active", label: "building" },
  review: { status: "review", label: "in review" },
  "needs-human": { status: "active", label: "needs human" },
  merged: { status: "done", label: "merged" },
  cancelled: { status: "cancelled", label: "cancelled" },
};

function look(state: string) {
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
    <article data-spec={spec.series_id} className={cn(CARD, STAGE_CARD[stage])}>
      <header className={HEAD}>
        <span className={JOB_ID}>{spec.series_id}</span>
        <span className="font-medium text-muted-foreground">Spec</span>
        <span className={SERIES}>
          {plans.length} {plural(plans.length, "plan", "plans")}
        </span>
        {stamp ? (
          <time className={JOB_DATE} title="Last stage change">
            {stamp}
          </time>
        ) : null}
      </header>
      <p className={FEATURE}>{spec.title || `Spec ${spec.series_id}`}</p>
      <Bar
        segments={plans.map((plan) => look(plan.state).status)}
        label={`${done} of ${plans.length} plans done`}
        text={`${done}/${plans.length} ${plural(plans.length, "plan", "plans")} done`}
      />
      <div className="mt-[0.65rem] border-t pt-[0.55rem]">
        {spec.goal ? (
          <p className="mt-1 text-[12px] text-muted-foreground leading-[1.55]">
            <InlineCode text={spec.goal} />
          </p>
        ) : null}
        <RowsBox
          label="Plans"
          done={done}
          total={plans.length}
          open={fold.open}
          onToggle={fold.onToggle}
        >
          {plans.map((plan) => {
            const row = look(plan.state);
            return (
              <TaskRow
                key={plan.job_id}
                status={row.status}
                number={`Plan ${plan.index}`}
                title={plan.title || undefined}
                state={row.label}
              />
            );
          })}
        </RowsBox>
      </div>
    </article>
  );
}
