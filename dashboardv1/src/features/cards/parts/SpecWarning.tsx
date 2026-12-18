import type { Job } from "@/api/types";
import { DIVIDED, SUMMARY } from "./styles";

// The spec warnings of a job, counted by their "; " parts. The box is open on a parked job.
export function SpecWarning({ job }: { job: Job }) {
  const warning = job.spec_warning;
  if (!warning) return null;
  const count = warning.split("; ").filter((part) => part.trim() !== "").length;
  return (
    <details open={job.stage === "needs-human"} className={DIVIDED}>
      <summary className={SUMMARY}>Spec warnings ({count})</summary>
      <p className="mt-[0.65rem] mb-[0.3rem] font-medium text-attention [overflow-wrap:anywhere]">
        {warning}
      </p>
    </details>
  );
}
