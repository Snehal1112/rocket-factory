import type { CostsView } from "@/api/types";
import { CopyChip } from "@/features/commands/CopyChip";
import { costRow, groupNames, jobsWord } from "@/lib/cost";
import { formatAge, formatTokens } from "@/lib/format";
import { cn } from "@/lib/utils";
import { RoleBar } from "./RoleBar";
import { CELL, TITLE } from "./styles";
import { Trend } from "./Trend";

const HEADS = ["size", "jobs", "median", "range", "notes"];
const PANEL = "mt-6 rounded-lg border bg-card p-3.5";

type Props = { costs: CostsView | null | undefined; now: number };

// The cost per job panel. A missing costs file is an empty panel with a hint, not an error.
export function CostsPanel({ costs, now }: Props) {
  const groups = costs?.groups ?? {};
  const names = groupNames(groups).filter((name) => groups[name].n > 0);
  if (names.length === 0) {
    return (
      <section aria-label="Cost per job" className={PANEL}>
        <h2 className={cn(TITLE, "mb-2.5")}>Cost per job</h2>
        <p className="text-muted-foreground">
          No cost history yet. Run <CopyChip command="factory costs" /> after a job merges, or wait
          for the next merge.
        </p>
      </section>
    );
  }
  const generated = costs?.generated_at ?? 0;
  const corrected = names.filter((name) => (groups[name].corrected?.n ?? 0) > 0);
  return (
    <section aria-label="Cost per job" className={PANEL}>
      <div className="mb-2.5 flex flex-wrap items-baseline gap-x-3 gap-y-1">
        <h2 className={TITLE}>Cost per job</h2>
        {generated > 0 && Number.isFinite(now) ? (
          <span className="text-muted-foreground">
            updated {formatAge(Math.max(0, now - generated))} ago
          </span>
        ) : null}
      </div>
      <div className="overflow-x-auto">
        <table className="w-full border-collapse text-[12.5px]">
          <caption className="sr-only">Weighted tokens per finished job, by plan size</caption>
          <thead>
            <tr>
              {HEADS.map((head, i) => (
                <th
                  key={head}
                  scope="col"
                  className={cn(
                    CELL,
                    "font-medium text-muted-foreground",
                    (i === 0 || i === HEADS.length - 1) && "text-left",
                  )}
                >
                  {head}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {names.map((name) => {
              const row = costRow(name, groups[name]);
              return (
                <tr key={name}>
                  <th scope="row" className={cn(CELL, "text-left font-semibold")}>
                    {row.name}
                  </th>
                  <td className={CELL}>{row.n}</td>
                  <td className={CELL}>
                    {row.median}
                    {row.approx ? (
                      <>
                        {" "}
                        <span
                          title="Output tokens were counted too low for some of these jobs, so the figure is a little low."
                          className="cursor-help"
                        >
                          ~
                        </span>
                      </>
                    ) : null}
                  </td>
                  <td className={CELL}>{row.range}</td>
                  <td className={cn(CELL, "text-left text-muted-foreground")}>{row.notes}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {corrected.length > 0 ? (
        <>
          <p className="mt-3 mb-1 text-xs text-muted-foreground">Exact counts only</p>
          <ul className="m-0 pl-4 text-[12.5px]">
            {corrected.map((name) => {
              const spread = groups[name].corrected;
              return (
                <li key={name}>
                  {name}: median {formatTokens(spread?.median ?? 0)} ({jobsWord(spread?.n ?? 0)})
                </li>
              );
            })}
          </ul>
        </>
      ) : null}
      <h3 className={cn(TITLE, "mt-4 mb-1.5")}>Where the tokens go</h3>
      <RoleBar roles={costs?.roles} />
      <Trend trend={costs?.trend} />
    </section>
  );
}
