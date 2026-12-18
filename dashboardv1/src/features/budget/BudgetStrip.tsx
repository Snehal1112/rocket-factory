import { type BudgetLevel, budgetStrip } from "@/lib/format";
import { cn } from "@/lib/utils";

const LEVELS: Record<BudgetLevel, string> = {
  none: "",
  ok: "border-border bg-card text-muted-foreground",
  warn: "border-attention bg-attention-wash text-attention",
  stop: "border-destructive bg-destructive-wash text-destructive",
};

// The daily budget strip. Hidden with no limit, a bad reply or no reply (an error). The text holds
// numbers and a fixed phrase only.
export function BudgetStrip({ usage }: { usage: unknown }) {
  const strip = budgetStrip(usage);
  if (strip.level === "none") return null;
  return (
    <p
      role="status"
      data-level={strip.level}
      className={cn("mt-4 rounded-lg border px-3 py-1.5", LEVELS[strip.level])}
    >
      {strip.text}
    </p>
  );
}
