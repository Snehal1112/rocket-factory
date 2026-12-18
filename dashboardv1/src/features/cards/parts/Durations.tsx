import type { Job } from "@/api/types";
import { STAGES } from "@/lib/board";
import { formatAge } from "@/lib/format";
import { cn } from "@/lib/utils";

// The time spent in each known stage. The stage the job is in now is marked.
export function Durations({ job }: { job: Pick<Job, "stage_durations"> }) {
  const known = job.stage_durations.flatMap((item) => {
    const stage = STAGES.find((candidate) => candidate.key === item.stage);
    return stage ? [{ ...item, title: stage.title }] : [];
  });
  if (known.length === 0) return null;
  return (
    <p
      className="mt-[0.35rem] flex flex-wrap gap-x-[0.8rem] text-[12px] text-muted-foreground"
      title="Time spent in each stage"
    >
      {known.map((item) => (
        <span
          key={item.stage}
          data-now={item.current ? "" : undefined}
          className={cn(item.current && "font-medium text-foreground")}
        >
          {item.title} {formatAge(item.seconds)}
        </span>
      ))}
    </p>
  );
}
