import type { Job } from "@/api/types";
import { formatTokens } from "@/lib/format";
import { cn } from "@/lib/utils";

const LEVEL_CLASS = {
  ok: "bg-success",
  warn: "bg-attention",
  stop: "bg-destructive",
};

// The bar is capped at 100 percent. The level is also written as text, never colour alone. The
// server already picked the higher of the board total and the running total.
export function TokenBar({ job }: { job: Pick<Job, "token_view"> }) {
  const view = job.token_view;
  if (!view) return null;
  const fraction = Math.min(Math.max(view.fraction, 0), 1);
  const level = fraction >= 1 ? "stop" : fraction >= 0.8 ? "warn" : "ok";
  const percent = Math.round(fraction * 100);
  const budget = view.budget > 0 ? ` of ${formatTokens(view.budget)}` : "";
  const title = view.live
    ? "Weighted tokens so far, including the agent that is running, against the job budget."
    : `Weighted tokens against the job budget. Raw: ${formatTokens(view.raw)}`;
  return (
    <div className="mt-2 grid gap-1" title={title}>
      <span className="text-xs text-muted-foreground">
        {formatTokens(view.weighted)}
        {budget} tokens ({percent}%{level === "ok" ? "" : `, ${level}`})
      </span>
      <span aria-hidden="true" className="h-1.5 overflow-hidden rounded-sm bg-muted">
        <span
          data-fill=""
          className={cn("block h-full", LEVEL_CLASS[level])}
          style={{ width: `${percent}%` }}
        />
      </span>
    </div>
  );
}
