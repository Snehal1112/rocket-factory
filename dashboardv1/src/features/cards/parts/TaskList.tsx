import type { ReactNode, SyntheticEvent } from "react";
import type { Job } from "@/api/types";
import { taskStatus } from "@/lib/board";
import { plural } from "@/lib/format";
import { cn } from "@/lib/utils";
import { InlineCode } from "./InlineCode";
import { SUMMARY, SUMMARY_SUM } from "./styles";
import { useFold } from "./useFold";

const TASK_LABEL = { pending: "waiting", active: "building", review: "in review", done: "done" };

export type RowStatus = "pending" | "active" | "review" | "done" | "cancelled";

// The bar segment of a row state, the same on the progress bar and on a task row.
export const SEG_CLASS: Record<RowStatus, string> = {
  pending: "bg-untested",
  active: "animate-pulse bg-primary motion-reduce:animate-none",
  review: "bg-primary",
  done: "bg-success",
  cancelled: "bg-untested",
};

const MARK_CLASS: Record<RowStatus, string> = {
  pending: "border-untested",
  active: "animate-pulse border-primary bg-primary motion-reduce:animate-none",
  review: "border-primary bg-primary",
  done: "border-success bg-success",
  cancelled: "border-attention",
};

const STATE_CLASS: Record<RowStatus, string> = {
  pending: "text-muted-foreground",
  active: "text-primary",
  review: "text-primary",
  done: "text-success",
  cancelled: "text-attention",
};

type Plan = NonNullable<Job["plan"]>;

// One segment per task, so the bar reads as which of the plan's tasks are finished.
export function Bar({
  segments,
  label,
  text,
}: {
  segments: RowStatus[];
  label: string;
  text: string;
}) {
  return (
    <div className="mt-[0.55rem] flex items-center gap-[0.6rem] text-[12px]">
      <span role="img" aria-label={label} className="flex min-w-16 flex-1 gap-[3px]">
        {segments.map((status, index) => (
          <span
            // Segments have no id and never reorder.
            // biome-ignore lint/suspicious/noArrayIndexKey: the list is static.
            key={index}
            className={cn("h-1.5 flex-1 rounded-[3px]", SEG_CLASS[status])}
          />
        ))}
      </span>
      <span className="flex-none whitespace-nowrap text-muted-foreground">{text}</span>
    </div>
  );
}

export function ProgressBar({ job }: { job: Pick<Job, "plan" | "stage"> }) {
  const tasks = job.plan?.tasks ?? [];
  if (tasks.length === 0) {
    const text = job.stage === "spec" ? "Plan is being written" : "No task list found";
    return (
      <div className="mt-[0.55rem] flex items-center gap-[0.6rem] text-[12px]">
        <span aria-hidden="true" className="flex min-w-16 flex-1 gap-[3px]">
          <span className="h-1.5 flex-1 rounded-[3px] border border-untested border-dashed" />
        </span>
        <span className="flex-none whitespace-nowrap text-muted-foreground">{text}</span>
      </div>
    );
  }
  const statuses = tasks.map(taskStatus);
  const done = statuses.filter((status) => status === "done").length;
  return (
    <Bar
      segments={statuses}
      label={`${done} of ${tasks.length} tasks done`}
      text={`${done}/${tasks.length} ${plural(tasks.length, "task", "tasks")} done`}
    />
  );
}

// One row of a task list: a status mark, the text and the state word.
export function TaskRow({
  status,
  number,
  title,
  state,
  ...rest
}: {
  status: RowStatus;
  number: string;
  title?: string;
  state: string;
  "data-task"?: string;
}) {
  return (
    <li
      {...rest}
      className="grid grid-cols-[0.9rem_minmax(0,1fr)_auto] items-baseline gap-x-2 border-[color-mix(in_oklch,var(--border)_70%,transparent)] border-t py-[0.3rem] first:border-t-0"
    >
      <span
        aria-hidden="true"
        className={cn(
          "size-[7px] self-center justify-self-center rounded-full border-[1.5px]",
          MARK_CLASS[status],
        )}
      />
      <span>
        <span className="font-semibold">{number}</span>
        {title ? (
          <>
            {" "}
            <InlineCode text={title} />
          </>
        ) : null}
      </span>
      <span className={cn("whitespace-nowrap", STATE_CLASS[status])}>{state}</span>
    </li>
  );
}

// A foldable box of rows under a divider, for the tasks of a job or the plans of a spec.
export function RowsBox({
  label,
  done,
  total,
  open,
  onToggle,
  children,
}: {
  label: string;
  done: number;
  total: number;
  open: boolean;
  onToggle: (event: SyntheticEvent<HTMLDetailsElement>) => void;
  children: ReactNode;
}) {
  return (
    <details open={open} onToggle={onToggle} className="mt-[0.65rem] border-t pt-2 text-[12px]">
      <summary className={SUMMARY}>
        {label}{" "}
        <span className={SUMMARY_SUM}>
          {done}/{total} done
        </span>
      </summary>
      <ol className="mt-2 list-none p-0">{children}</ol>
    </details>
  );
}

// The plan title, its goal and the foldable task list. The list is open until the job has merged.
export function TaskList({ job }: { job: Pick<Job, "plan" | "stage"> }) {
  const plan: Plan | null | undefined = job.plan;
  const fold = useFold(job.stage !== "merged");
  if (!plan) return null;
  const tasks = plan.tasks;
  if (!plan.title && !plan.goal && tasks.length === 0) return null;
  const done = tasks.filter((task) => taskStatus(task) === "done").length;
  return (
    <div className="mt-[0.65rem] border-t pt-[0.55rem]">
      {plan.title ? (
        <p className="m-0 font-semibold text-[12.5px]">
          <InlineCode text={plan.title} />
        </p>
      ) : null}
      {plan.goal ? (
        <p className="mt-1 text-[12px] text-muted-foreground leading-[1.55]">
          <InlineCode text={plan.goal} />
        </p>
      ) : null}
      {tasks.length > 0 ? (
        <RowsBox
          label="Tasks"
          done={done}
          total={tasks.length}
          open={fold.open}
          onToggle={fold.onToggle}
        >
          {tasks.map((task) => {
            const status = taskStatus(task);
            return (
              <TaskRow
                key={task.number}
                data-task={status}
                status={status}
                number={`Task ${task.number}`}
                title={task.title}
                state={TASK_LABEL[status]}
              />
            );
          })}
        </RowsBox>
      ) : null}
    </div>
  );
}
