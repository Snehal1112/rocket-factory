import type { Job } from "@/api/types";
import { reviewRoles } from "@/lib/board";
import { cn } from "@/lib/utils";

const STATE_CLASS: Record<string, string> = {
  pending: "bg-muted text-muted-foreground",
  running: "bg-primary-wash text-primary",
  pass: "bg-success-wash text-success",
  changes: "bg-destructive-wash text-destructive",
  skipped: "bg-muted text-muted-foreground",
  failed: "bg-destructive-wash text-destructive",
};

function ReviewChip({ role, state }: { role: string; state: string | undefined }) {
  const shown = state !== undefined && state in STATE_CLASS ? state : "pending";
  return (
    <span
      title={`${role}: ${shown}`}
      className={cn("rounded-full px-2 py-0.5 text-xs", STATE_CLASS[shown])}
    >
      {role} {shown}
    </span>
  );
}

// One chip per review role of the job.
export function ReviewChips({ job }: { job: Pick<Job, "reviews"> }) {
  return (
    <div className="mt-2 flex flex-wrap gap-1.5">
      {reviewRoles(job).map((role) => (
        <ReviewChip key={role} role={role} state={job.reviews[role]} />
      ))}
    </div>
  );
}
