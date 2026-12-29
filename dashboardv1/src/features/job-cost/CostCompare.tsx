import type { JobCost } from "@/api/types";
import { comparedWith, compareRows, costRatio, costTotal } from "@/lib/job-cost";
import { cn } from "@/lib/utils";

// The total, its ratio to the typical cost and the jobs it is compared with. A reply without a
// summary, from an older server, shows the total only.
export function CostHeader({ cost }: { cost: JobCost }) {
  const ratio = costRatio(cost);
  return (
    <div className="mt-1 grid gap-1">
      <p className="flex flex-wrap items-baseline gap-x-4 text-lg font-semibold tabular-nums">
        <span>{costTotal(cost)}</span>
        {ratio ? (
          <span className={cn("text-sm", ratio.high && "text-attention")}>{ratio.text}</span>
        ) : null}
      </p>
      {cost.summary ? <p className="text-muted-foreground">{comparedWith(cost)}</p> : null}
    </div>
  );
}

// The job's figures next to the typical ones. Without a typical job the last column is left out.
export function CostCompare({ cost }: { cost: JobCost }) {
  const rows = compareRows(cost);
  if (rows.length === 0) return null;
  const typical = rows.some((row) => row.typical !== null);
  return (
    <div className="mt-3 overflow-x-auto">
      <table aria-label="Comparison" className="w-full text-left tabular-nums">
        <thead className="text-muted-foreground">
          <tr>
            <th scope="col" className="py-1 pr-4 font-medium">
              <span className="sr-only">Figure</span>
            </th>
            <th scope="col" className="py-1 pr-4 text-right font-medium">
              This job
            </th>
            {typical ? (
              <th scope="col" className="py-1 text-right font-medium">
                Typical
              </th>
            ) : null}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.label} className="border-t">
              <th scope="row" className="py-1 pr-4 font-normal">
                {row.label}
              </th>
              <td className="py-1 pr-4 text-right">{row.job}</td>
              {typical ? <td className="py-1 text-right">{row.typical}</td> : null}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
