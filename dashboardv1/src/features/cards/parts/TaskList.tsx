import type { Job } from "@/api/types";
import { taskStatus } from "@/lib/board";
import { plural } from "@/lib/format";
import { cn } from "@/lib/utils";
import { InlineCode } from "./InlineCode";
import { useFold } from "./useFold";

const TASK_LABEL = { pending: "waiting", active: "building", review: "in review", done: "done" };

const SEG_CLASS = {
  pending: "bg-untested",
  active: "bg-attention",
  review: "bg-primary",
  done: "bg-success",
};

type Plan = NonNullable<Job["plan"]>;

// One segment per task, so the bar reads as which of the plan's tasks are finished.
export function ProgressBar({ job }: { job: Pick<Job, "plan" | "stage"> }) {
  const tasks = job.plan?.tasks ?? [];
  if (tasks.length === 0) {
    const text = job.stage === "spec" ? "Plan is being written" : "No task list found";
    return (
      <div className="mt-2 flex items-center gap-2 text-xs text-muted-foreground">
        <span aria-hidden="true" className="flex h-1.5 w-24 gap-0.5">
          <span className="flex-1 rounded-sm bg-untested" />
        </span>
        <span>{text}</span>
      </div>
    );
  }
  const done = tasks.filter((task) => taskStatus(task) === "done").length;
  return (
    <div className="mt-2 flex items-center gap-2 text-xs text-muted-foreground">
      <span
        role="img"
        aria-label={`${done} of ${tasks.length} tasks done`}
        className="flex h-1.5 flex-1 gap-0.5"
      >
        {tasks.map((task) => (
          <span
            key={task.number}
            className={cn("flex-1 rounded-sm", SEG_CLASS[taskStatus(task)])}
          />
        ))}
      </span>
      <span>
        {done}/{tasks.length} {plural(tasks.length, "task", "tasks")} done
      </span>
    </div>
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
    <div className="mt-2">
      {plan.title ? (
        <p className="font-semibold">
          <InlineCode text={plan.title} />
        </p>
      ) : null}
      {plan.goal ? (
        <p className="text-muted-foreground">
          <InlineCode text={plan.goal} />
        </p>
      ) : null}
      {tasks.length > 0 ? (
        <details open={fold.open} onToggle={fold.onToggle} className="mt-1">
          <summary className="cursor-pointer text-xs text-muted-foreground">
            Tasks{" "}
            <span>
              {done}/{tasks.length} done
            </span>
          </summary>
          <ol className="mt-1 grid gap-1">
            {tasks.map((task) => {
              const status = taskStatus(task);
              return (
                <li key={task.number} className="flex items-baseline gap-2" data-task={status}>
                  <span
                    aria-hidden="true"
                    className={cn("size-2 shrink-0 rounded-full", SEG_CLASS[status])}
                  />
                  <span className="flex-1">
                    <span className="text-muted-foreground">Task {task.number}</span>{" "}
                    <InlineCode text={task.title} />
                  </span>
                  <span className="text-xs text-muted-foreground">{TASK_LABEL[status]}</span>
                </li>
              );
            })}
          </ol>
        </details>
      ) : null}
    </div>
  );
}
