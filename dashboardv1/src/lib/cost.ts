import type { CostsView, Job } from "@/api/types";
import { formatTokens } from "./format";

type Group = CostsView["groups"][string];
type Marker = NonNullable<CostsView["trend"]>["markers"][number];
export type GroupTrend = Marker["groups"][string];
type Side = GroupTrend["before"];

export const GROUP_ORDER = ["small", "medium", "complex", "all"];
const ROLE_CLASS = ["builder", "committer", "reviewer", "message", "kb"];
const FEW_JOBS = 3;
const TREND_BAR_MAX = 200;
const TREND_ROW_HEIGHT = 36;
const TREND_VERDICTS = ["fell", "rose"];

// The known groups in the usual order, then the others in the order they came.
export function groupNames(groups: Record<string, unknown>): string[] {
  const keys = Object.keys(groups);
  return [
    ...GROUP_ORDER.filter((name) => keys.includes(name)),
    ...keys.filter((name) => !GROUP_ORDER.includes(name)),
  ];
}

export function jobsWord(n: number): string {
  return n === 1 ? "1 job" : `${n} jobs`;
}

// The words that tell a reader how far to trust a figure.
function estimateNotes(group: string, n: number, nApprox: number): string {
  const notes = [group === "all" ? "all sizes" : group, jobsWord(n)];
  if (n < FEW_JOBS) notes.push("few jobs");
  if (nApprox > 0) notes.push(`${nApprox} approximate`);
  return notes.join(", ");
}

// One line on a card: the estimate before the job merges, the actual cost against it afterwards.
export function estimateLine(job: Job | undefined): string {
  const estimate = job?.estimate;
  if (!job || !estimate) return "";
  const range = `${formatTokens(estimate.low)} to ${formatTokens(estimate.high)}`;
  const actual = Number(job.token_view?.weighted);
  if (job.stage === "merged" && Number.isFinite(actual) && actual > 0) {
    const word = actual > estimate.high ? "above" : actual < estimate.low ? "below" : "within";
    return `Cost ${formatTokens(actual)}, estimate ${range}: ${word} the range`;
  }
  return `Estimated ${range} weighted (${estimateNotes(estimate.group, estimate.n, estimate.n_approx)})`;
}

export type RoleSegment = { role: string; pct: number; className: string };

// A role gets a colour class only when it is a known name, never from file text.
function roleClass(role: string): string {
  return ROLE_CLASS.includes(role) ? `role-${role}` : "role-other";
}

// The segments of the role bar. Shares are rounded and clamped, and a share that is not a positive
// finite number is skipped.
export function roleBar(roles: Record<string, number> | null | undefined): RoleSegment[] {
  return Object.entries(roles ?? {})
    .filter(([, pct]) => Number.isFinite(pct) && pct > 0)
    .map(([role, pct]) => ({
      role,
      pct: Math.max(0, Math.min(100, Math.round(pct))),
      className: roleClass(role),
    }));
}

export type CostRow = {
  name: string;
  n: number;
  median: string;
  range: string;
  notes: string;
  approx: boolean;
};

export function costRow(name: string, group: Group): CostRow {
  const approx = group.n_approx > 0;
  const notes: string[] = [];
  if (group.n < FEW_JOBS) notes.push("few jobs");
  if (approx) notes.push(`${group.n_approx} of ${group.n} approximate`);
  return {
    name,
    n: group.n,
    median: formatTokens(group.median),
    range: `${formatTokens(group.low)} to ${formatTokens(group.high)}`,
    notes: notes.join(", "),
    approx,
  };
}

function finiteOrNull(value: number | null | undefined): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function perLineMedian(side: Side): number | null {
  return finiteOrNull(side.per_line?.median);
}

// "before -> after" for one figure, with a dash for a missing side.
function pair(
  before: number | null | undefined,
  after: number | null | undefined,
  suffix: string,
): string {
  const show = (value: number | null | undefined) =>
    finiteOrNull(value) === null ? "-" : `${value}${suffix}`;
  return `${show(before)} -> ${show(after)}`;
}

function change(pct: number | null | undefined): string {
  const n = finiteOrNull(pct);
  return n === null ? "-" : `${n > 0 ? "+" : ""}${n}%`;
}

// A class only for the two verdicts that get a colour.
function verdictClass(verdict: string): string {
  return TREND_VERDICTS.includes(verdict) ? `trend-verdict-${verdict}` : "";
}

export type TrendRow =
  | { name: string; kind: "no-data"; text: string }
  | {
      name: string;
      kind: "figures";
      before: string;
      after: string;
      change: string;
      verdict: string;
      verdictClass: string;
      turns: string;
      resumed: string;
      rework: string;
      parked: string;
    };

export type TrendBar = { side: "before" | "after"; label: string; y: number; width: number };
export type TrendChartRow = {
  name: string;
  y: number;
  verdict: string;
  verdictClass: string;
  bars: TrendBar[];
};
export type TrendChart = { title: string; height: number; rows: TrendChartRow[] };

function trendRow(name: string, group: GroupTrend): TrendRow {
  const { before, after } = group;
  if (group.verdict === "not-enough-data") {
    return {
      name,
      kind: "no-data",
      text: `not enough data (${before.n} before, ${after.n} after)`,
    };
  }
  const line = (side: Side) => {
    const median = perLineMedian(side);
    return median === null ? "-" : `${median} tokens per line`;
  };
  return {
    name,
    kind: "figures",
    before: line(before),
    after: line(after),
    change: change(group.change_pct),
    verdict: group.verdict,
    verdictClass: verdictClass(group.verdict),
    turns: pair(before.median_turns, after.median_turns, ""),
    resumed: pair(before.resumed_pct, after.resumed_pct, "%"),
    rework: pair(before.rework_pct, after.rework_pct, "%"),
    parked: pair(before.park_pct, after.park_pct, "%"),
  };
}

// Two bars per group with figures. Bars scale to the larger median of the marker, so zero gives no bar.
function trendChart(names: string, rows: [string, GroupTrend][]): TrendChart | null {
  const charted = rows.flatMap(([name, group]) => {
    const before = perLineMedian(group.before);
    const after = perLineMedian(group.after);
    return before === null || after === null ? [] : [{ name, group, before, after }];
  });
  if (!charted.length) return null;
  const max = Math.max(...charted.flatMap((item) => [item.before, item.after]));
  const bar = (name: string, side: "before" | "after", median: number, y: number): TrendBar[] =>
    max > 0
      ? [
          {
            side,
            label: `${name} ${side}: ${median} tokens per line`,
            y,
            width: Math.round((median / max) * TREND_BAR_MAX),
          },
        ]
      : [];
  return {
    title: `Tokens per changed line before and after ${names}`,
    height: charted.length * TREND_ROW_HEIGHT + 4,
    rows: charted.map((item, i) => {
      const y = i * TREND_ROW_HEIGHT + 4;
      return {
        name: item.name,
        y,
        verdict: item.group.verdict,
        verdictClass: verdictClass(item.group.verdict),
        bars: [
          ...bar(item.name, "before", item.before, y),
          ...bar(item.name, "after", item.after, y + 14),
        ],
      };
    }),
  };
}

// The table rows and the bar chart of one trend marker.
export function trendRows(
  names: string,
  rows: [string, GroupTrend][],
): { table: TrendRow[]; chart: TrendChart | null } {
  return {
    table: rows.map(([name, group]) => trendRow(name, group)),
    chart: trendChart(names, rows),
  };
}
