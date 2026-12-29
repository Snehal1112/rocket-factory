import type { JobCost } from "@/api/types";
import { runCells } from "@/lib/job-cost";

const COLUMNS = [
  "#",
  "Role",
  "Round",
  "Model",
  "Time",
  "Turns",
  "Context start",
  "Context end",
  "Resumed",
  "Cost",
  "Stop",
];

// Every run of the job in log order. The table scrolls sideways inside itself on a narrow screen.
export function CostRuns({ runs }: { runs: JobCost["runs"] }) {
  return (
    <section className="mt-4">
      <h3 className="text-sm font-semibold">Runs</h3>
      <div className="mt-1 overflow-x-auto">
        <table aria-label="Runs" className="w-full text-left whitespace-nowrap tabular-nums">
          <thead className="text-muted-foreground">
            <tr>
              {COLUMNS.map((name) => (
                <th key={name} scope="col" className="py-1 pr-4 font-medium">
                  {name}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {runs.map((run, index) => {
              const cells = runCells(run);
              return (
                // The log has no run id, so the position in the log is the key.
                // biome-ignore lint/suspicious/noArrayIndexKey: the list never reorders.
                <tr key={index} className="border-t">
                  <td className="py-1 pr-4">{index + 1}</td>
                  <td className="py-1 pr-4">{run.role || "agent"}</td>
                  <td className="py-1 pr-4">{run.round}</td>
                  <td className="py-1 pr-4">{run.model || "unknown"}</td>
                  <td className="py-1 pr-4">{cells.time}</td>
                  <td className="py-1 pr-4">{cells.turns}</td>
                  <td className="py-1 pr-4">{cells.startCtx}</td>
                  <td className="py-1 pr-4">{cells.endCtx}</td>
                  <td className="py-1 pr-4">{cells.resumed}</td>
                  <td className="py-1 pr-4">{cells.cost}</td>
                  <td className="py-1 pr-4">{cells.stop}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </section>
  );
}

// The gates that sent the job back, oldest first. Left out when there is none.
export function CostSetbacks({ setbacks }: { setbacks: JobCost["setbacks"] }) {
  if (!setbacks || setbacks.length === 0) return null;
  return (
    <section className="mt-4">
      <h3 className="text-sm font-semibold">Sent back</h3>
      <ul className="mt-1 grid gap-1">
        {setbacks.map((setback, index) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: the list never reorders.
          <li key={index} className="flex flex-wrap gap-x-2">
            <span className="font-medium">{setback.gate}</span>
            <span className="text-muted-foreground">round {setback.round}</span>
            <span className="[overflow-wrap:anywhere] whitespace-pre-wrap">{setback.detail}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}
