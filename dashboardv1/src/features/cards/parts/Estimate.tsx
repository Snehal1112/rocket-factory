import type { Job } from "@/api/types";
import { estimateLine } from "@/lib/cost";

// The cost estimate of a job, and after the merge the real cost against it.
export function Estimate({ job }: { job: Job }) {
  const line = estimateLine(job);
  if (line === "") return null;
  return <p className="mt-1.5 text-muted-foreground text-xs">{line}</p>;
}
