import type { Job } from "@/api/types";

// The spec warnings of a job, counted by their "; " parts. The box is open on a parked job.
export function SpecWarning({ job }: { job: Job }) {
  const warning = job.spec_warning;
  if (!warning) return null;
  const count = warning.split("; ").filter((part) => part.trim() !== "").length;
  return (
    <details open={job.stage === "needs-human"} className="mt-2 border-t pt-2 text-xs">
      <summary className="cursor-pointer text-muted-foreground">Spec warnings ({count})</summary>
      <p className="mt-1 [overflow-wrap:anywhere]">{warning}</p>
    </details>
  );
}
