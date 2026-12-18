import type { Job, SpecCard } from "@/api/types";
import { providerLabel } from "@/lib/board";

const PILL = "whitespace-nowrap rounded-full border px-1.5 text-muted-foreground";
const TAG = "rounded-full bg-muted px-1.5 text-[10.5px] lowercase";

// The series, provider, issue and spec chips of a card head. Each one shows only when it has data.
export function Chips({ job, specs = [] }: { job: Job; specs?: SpecCard[] }) {
  const { series } = job;
  const inSeries = series !== undefined && series.total >= 2;
  const position = inSeries ? Math.min(Math.max(series.index, 1), series.total) : 0;
  const spec = series?.id ? specs.find((item) => item.series_id === series.id) : undefined;
  const specLabel = spec?.title ? `Spec ${series?.id}: ${spec.title}` : `Spec ${series?.id}`;
  const provider = providerLabel(job);
  const issue = job.intake_issue;
  return (
    <>
      {inSeries ? (
        <span className={PILL} title={`Plan ${position} of ${series.total} in this series`}>
          plan {position} of {series.total}
        </span>
      ) : null}
      {provider ? (
        <span className={TAG} title="Agent CLI">
          {provider}
        </span>
      ) : null}
      {issue !== undefined && Number.isInteger(issue) && issue > 0 ? (
        <span className={TAG} title="Made from this issue">
          issue #{issue}
        </span>
      ) : null}
      {inSeries && series.id ? (
        <span className={PILL} title={specLabel}>
          spec {series.id}
        </span>
      ) : null}
    </>
  );
}
