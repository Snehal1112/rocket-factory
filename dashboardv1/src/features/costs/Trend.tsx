import type { CostsView } from "@/api/types";
import { GROUP_ORDER, type TrendChart, type TrendRow, trendRows } from "@/lib/cost";
import { cn } from "@/lib/utils";
import { CELL, TITLE } from "./styles";

type Marker = NonNullable<CostsView["trend"]>["markers"][number];

const VERDICT_TEXT: Record<string, string> = {
  "trend-verdict-fell": "text-success",
  "trend-verdict-rose": "text-destructive",
};
const VERDICT_FILL: Record<string, string> = {
  "trend-verdict-fell": "fill-success",
  "trend-verdict-rose": "fill-destructive",
};
const COLUMNS = [
  "size",
  "before",
  "after",
  "change",
  "verdict",
  "turns",
  "resumed",
  "rework",
  "parked",
];

function Row({ row }: { row: TrendRow }) {
  const head = (
    <th scope="row" className={cn(CELL, "text-left font-semibold")}>
      {row.name}
    </th>
  );
  if (row.kind === "no-data") {
    return (
      <tr>
        {head}
        <td colSpan={8} className={cn(CELL, "text-left text-muted-foreground")}>
          {row.text}
        </td>
      </tr>
    );
  }
  return (
    <tr>
      {head}
      <td className={CELL}>{row.before}</td>
      <td className={CELL}>{row.after}</td>
      <td className={CELL}>{row.change}</td>
      <td className={cn(CELL, row.verdictClass, VERDICT_TEXT[row.verdictClass])}>{row.verdict}</td>
      <td className={CELL}>{row.turns}</td>
      <td className={CELL}>{row.resumed}</td>
      <td className={CELL}>{row.rework}</td>
      <td className={cn(CELL, "text-left")}>{row.parked}</td>
    </tr>
  );
}

function Chart({ chart }: { chart: TrendChart }) {
  return (
    <svg
      role="img"
      viewBox={`0 0 320 ${chart.height}`}
      className="trend-chart mt-2 h-auto max-w-full"
    >
      <title>{chart.title}</title>
      {chart.rows.map((row) => (
        <g key={row.name}>
          <text x={0} y={row.y + 14} className="fill-foreground text-[11px]">
            {row.name}
          </text>
          {row.bars.map((bar) => (
            <rect
              key={bar.side}
              x={70}
              y={bar.y}
              width={bar.width}
              height={10}
              rx={2}
              aria-label={bar.label}
              className={cn(
                `trend-bar trend-${bar.side}`,
                bar.side === "before" ? "fill-muted-foreground" : "fill-primary",
              )}
            />
          ))}
          <text
            x={274}
            y={row.y + 14}
            className={cn(
              "trend-label fill-foreground text-[11px]",
              row.verdictClass,
              VERDICT_FILL[row.verdictClass],
            )}
          >
            {row.verdict}
          </text>
        </g>
      ))}
    </svg>
  );
}

function MarkerBlock({ marker }: { marker: Marker }) {
  const names = marker.names.join(", ");
  const groups = marker.groups;
  const keys = [
    ...GROUP_ORDER.filter((key) => key in groups),
    ...Object.keys(groups).filter((key) => !GROUP_ORDER.includes(key)),
  ];
  const { table, chart } = trendRows(
    names,
    keys.map((key) => [key, groups[key]]),
  );
  return (
    <>
      <h4 className="mt-4 mb-1.5 text-[12.5px] font-semibold">
        {names} (cut at {marker.cut})
      </h4>
      {table.length === 0 ? (
        <p className="text-muted-foreground">No jobs with data around this cut.</p>
      ) : (
        <>
          <div className="overflow-x-auto">
            <table className="w-full border-collapse text-[12.5px]">
              <caption className="sr-only">Cost per changed line before and after {names}</caption>
              <thead>
                <tr>
                  {COLUMNS.map((name) => (
                    <th
                      key={name}
                      scope="col"
                      className={cn(
                        CELL,
                        "font-medium text-muted-foreground",
                        name === "size" && "text-left",
                      )}
                    >
                      {name}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {table.map((row) => (
                  <Row key={row.name} row={row} />
                ))}
              </tbody>
            </table>
          </div>
          {chart ? <Chart chart={chart} /> : null}
        </>
      )}
    </>
  );
}

// The trend block under the cost panel. Empty without markers and warnings.
export function Trend({ trend }: { trend: CostsView["trend"] }) {
  if (!trend || (trend.markers.length === 0 && trend.warnings.length === 0)) return null;
  return (
    <div className="cost-trend">
      <h3 className={cn(TITLE, "mt-4 mb-1.5")}>Cost trend</h3>
      {trend.markers.map((marker) => (
        <MarkerBlock key={marker.names.join(",") + marker.cut} marker={marker} />
      ))}
      {trend.warnings.map((warning) => (
        <p key={warning} className="mt-3 text-xs text-muted-foreground">
          {warning}
        </p>
      ))}
    </div>
  );
}
