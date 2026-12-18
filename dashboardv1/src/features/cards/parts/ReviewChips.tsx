import type { Job } from "@/api/types";
import { reviewRoles } from "@/lib/board";
import { cn } from "@/lib/utils";
import { CHIP } from "./styles";

const STATE_CLASS: Record<string, string> = {
  pending: "",
  running: "border-primary bg-primary-wash text-primary",
  pass: "border-success bg-success-wash text-success",
  changes: "border-destructive bg-destructive-wash text-destructive",
  skipped: "",
  failed: "border-destructive bg-destructive-wash text-destructive",
};

function ReviewChip({ role, state }: { role: string; state: string | undefined }) {
  const shown = state !== undefined && state in STATE_CLASS ? state : "pending";
  return (
    <span title={`${role}: ${shown}`} className={cn(CHIP, STATE_CLASS[shown])}>
      {role} {shown}
    </span>
  );
}

// One chip per review role of the job.
export function ReviewChips({ job }: { job: Pick<Job, "reviews"> }) {
  return (
    <div className="mt-[0.6rem] flex flex-wrap gap-[0.3rem]">
      {reviewRoles(job).map((role) => (
        <ReviewChip key={role} role={role} state={job.reviews[role]} />
      ))}
    </div>
  );
}
