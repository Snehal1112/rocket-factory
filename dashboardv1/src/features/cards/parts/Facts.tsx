import type { Job } from "@/api/types";

// The fields that name where the job lives. A field with no value is left out.
function rows(job: Job): [string, string | null | undefined, boolean][] {
  return [
    ["branch", job.branch, true],
    ["worktree", job.worktree, true],
    ["plan", job.dir, true],
    ["builder", job.builder_id, false],
    ["slug", job.slug, false],
  ];
}

// The folded "Branch and files" box. A job with no fields has no box.
export function Facts({ job }: { job: Job }) {
  const shown = rows(job).filter(([, value]) => value);
  if (shown.length === 0) return null;
  return (
    <details className="mt-2 border-t pt-2 text-xs">
      <summary className="cursor-pointer text-muted-foreground">Branch and files</summary>
      <dl className="mt-2 grid grid-cols-[max-content_minmax(0,1fr)] gap-x-3 gap-y-1">
        {shown.map(([label, value, path]) => (
          <div key={label} className="contents">
            <dt className="text-muted-foreground">{label}</dt>
            <dd className={path ? "[overflow-wrap:anywhere]" : undefined}>{value}</dd>
          </div>
        ))}
      </dl>
    </details>
  );
}
