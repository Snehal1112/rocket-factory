import type { CostSummary, JobCost } from "@/api/types";
import { formatTokens, plural } from "./format";

export type CostView = "run" | "role" | "type";

export type CostBar = {
  key: string; // Unique in its view.
  label: string; // The axis text.
  micro: number | null; // Null when no run in the bar has a price.
  text: string; // The figure at the end of the bar.
  color: string; // A theme token, such as "var(--primary)".
  detail: string[]; // The hover lines.
};

type Run = JobCost["runs"][number];
type Split = Run["tokens"];
type TokenType = keyof Split;

// The token types in the order of the "type" view and of the hover lines.
const TYPES: { field: TokenType; label: string; color: string }[] = [
  { field: "cache_write", label: "Cache write", color: "var(--primary)" },
  { field: "cache_read", label: "Cache read", color: "var(--muted-foreground)" },
  { field: "output", label: "Output", color: "var(--attention)" },
  { field: "input", label: "Input", color: "var(--input)" },
];

const ROLE_COLORS: Record<string, string> = {
  builder: "var(--primary)",
  reviewer: "var(--muted-foreground)",
  "security-review": "var(--attention)",
};
const OTHER_COLOR = "var(--input)";
const NO_PRICE = "no price";
const UNDER_A_CENT = 5000;

// Dollars from micro-dollars. A real cost below half a cent is never shown as zero.
export function formatUsd(micro: number): string {
  if (micro <= 0) return "$0.00";
  if (micro < UNDER_A_CENT) return "under $0.01";
  const cents = Math.round(micro / 10000);
  const dollars = Math.floor(cents / 100).toLocaleString("en-US");
  return `$${dollars}.${String(cents % 100).padStart(2, "0")}`;
}

function roleName(role: string): string {
  if (role === "") return "agent";
  return role === "security-review" ? "security" : role;
}

function splitTotal(split: Split): number {
  return split.input + split.cache_write + split.cache_read + split.output;
}

function sum(values: number[]): number {
  return values.reduce((a, b) => a + b, 0);
}

function tokenLines(tokens: Split): string[] {
  return TYPES.map((t) => `${t.label.toLowerCase()} ${formatTokens(tokens[t.field])}`);
}

function shareText(micro: number, total: number): string {
  const share = total > 0 ? Math.round((micro * 100) / total) : 0;
  return `${formatUsd(micro)} (${share}%)`;
}

function orNotRecorded(value: number | null | undefined, text: (value: number) => string): string {
  return value === null || value === undefined ? NOT_RECORDED : text(value);
}

// The price of one run, with a ~ when it is approximate.
function runCost(run: Run): string {
  if (!run.micro_usd) return NO_PRICE;
  return `${run.approximate ? "~" : ""}${formatUsd(splitTotal(run.micro_usd))}`;
}

function runBars(runs: Run[]): CostBar[] {
  return runs.map((run, index) => {
    const n = index + 1;
    const micro = run.micro_usd ? splitTotal(run.micro_usd) : null;
    return {
      key: `run-${n}`,
      label: `${n} R${run.round} ${roleName(run.role)}`,
      micro,
      text: runCost(run),
      color: ROLE_COLORS[run.role] ?? OTHER_COLOR,
      detail: [run.model || "unknown model", ...tokenLines(run.tokens)],
    };
  });
}

function roleBars(cost: JobCost): CostBar[] {
  const groups = new Map<string, Run[]>();
  for (const run of cost.runs) {
    const group = groups.get(run.role) ?? [];
    group.push(run);
    groups.set(run.role, group);
  }
  return [...groups].map(([role, runs]) => {
    const priced = runs.flatMap((run) => (run.micro_usd ? [splitTotal(run.micro_usd)] : []));
    const micro = priced.length > 0 ? sum(priced) : null;
    const partial = priced.length > 0 && priced.length < runs.length;
    const text =
      micro === null
        ? NO_PRICE
        : `${partial ? "at least " : ""}${shareText(micro, cost.total_micro_usd)}`;
    const tokens = {
      input: sum(runs.map((run) => run.tokens.input)),
      cache_write: sum(runs.map((run) => run.tokens.cache_write)),
      cache_read: sum(runs.map((run) => run.tokens.cache_read)),
      output: sum(runs.map((run) => run.tokens.output)),
    };
    return {
      key: `role-${role}`,
      label: roleName(role),
      micro,
      text,
      color: ROLE_COLORS[role] ?? OTHER_COLOR,
      detail: [`${runs.length} ${plural(runs.length, "run", "runs")}`, ...tokenLines(tokens)],
    };
  });
}

function typeBars(cost: JobCost): CostBar[] {
  const priced = cost.runs.flatMap((run) => (run.micro_usd ? [run.micro_usd] : []));
  if (priced.length === 0) return [];
  return TYPES.map((type) => {
    const micro = sum(priced.map((split) => split[type.field]));
    const tokens = sum(cost.runs.map((run) => run.tokens[type.field]));
    return {
      key: `type-${type.field}`,
      label: type.label,
      micro,
      text: shareText(micro, cost.total_micro_usd),
      color: type.color,
      detail: [`${type.label.toLowerCase()} ${formatTokens(tokens)}`],
    };
  });
}

export function costBars(cost: JobCost, view: CostView): CostBar[] {
  if (view === "run") return runBars(cost.runs);
  return view === "role" ? roleBars(cost) : typeBars(cost);
}

export function costTotal(cost: JobCost): string {
  if (!cost.runs.some((run) => run.micro_usd)) return "No price for this job";
  const minimum = cost.unpriced > 0 ? "at least " : "";
  return `${minimum}${formatUsd(cost.total_micro_usd)} estimated`;
}

const NOT_RECORDED = "not recorded";
const HIGH_RATIO = 1.5;
const SECS_PER_MIN = 60;

// Seconds under a minute, else whole minutes.
export function formatSecs(secs: number): string {
  return secs < SECS_PER_MIN ? `${Math.round(secs)} s` : `${Math.round(secs / SECS_PER_MIN)} min`;
}

function countText(value: number): string {
  return Math.round(value).toLocaleString("en-US");
}

const ROWS: { label: string; field: keyof CostSummary; text: (value: number) => string }[] = [
  { label: "Changed lines", field: "lines", text: countText },
  { label: "Agent runs", field: "runs", text: countText },
  { label: "Review rounds", field: "rounds", text: countText },
  { label: "Turns", field: "turns", text: countText },
  { label: "Agent time", field: "secs", text: formatSecs },
  { label: "Builder", field: "builder_micro_usd", text: formatUsd },
  { label: "Code review", field: "reviewer_micro_usd", text: formatUsd },
  { label: "Security review", field: "security_micro_usd", text: formatUsd },
];

// The rows of the comparison table. Empty when the reply is from a server without a summary.
export function compareRows(
  cost: JobCost,
): { label: string; job: string; typical: string | null }[] {
  const { summary, typical } = cost;
  if (!summary) return [];
  return ROWS.map(({ label, field, text }) => ({
    label,
    job: orNotRecorded(summary[field], text),
    typical: typical ? orNotRecorded(typical[field], text) : null,
  }));
}

// The cells of one row of the run table. A missing figure reads as not recorded.
export function runCells(run: Run): {
  time: string;
  turns: string;
  startCtx: string;
  endCtx: string;
  resumed: string;
  cost: string;
  stop: string;
} {
  let resumed = NOT_RECORDED;
  if (typeof run.resumed === "boolean") resumed = run.resumed ? "yes" : "no";
  return {
    time: orNotRecorded(run.secs, formatSecs),
    turns: orNotRecorded(run.turns, countText),
    startCtx: orNotRecorded(run.start_ctx, formatTokens),
    endCtx: orNotRecorded(run.end_ctx, formatTokens),
    resumed,
    cost: runCost(run),
    stop: !run.stop || run.stop === "done" ? "" : run.stop,
  };
}

// The job's cost against the typical one. Null without a typical cost, without a price, or when
// an unpriced run leaves the total partial.
export function costRatio(cost: JobCost): { text: string; high: boolean } | null {
  const typical = cost.typical?.total_micro_usd;
  if (!typical || typical <= 0 || cost.total_micro_usd <= 0 || cost.unpriced > 0) return null;
  // The colour follows the figure on screen, so 1.46 reads 1.5x and is marked.
  const shown = Math.round((cost.total_micro_usd / typical) * 10) / 10;
  return {
    text: `${shown.toFixed(1)}x the typical ${formatUsd(typical)}`,
    high: shown >= HIGH_RATIO,
  };
}

// Says which jobs the typical figures come from.
export function comparedWith(cost: JobCost): string {
  const { typical } = cost;
  if (!typical) return "Not enough finished jobs to compare yet";
  if (typical.min_lines === null || typical.max_lines === null) {
    return `Compared with all ${countText(typical.jobs)} merged jobs`;
  }
  const range = `${countText(typical.min_lines)} to ${countText(typical.max_lines)}`;
  return `Compared with ${countText(typical.jobs)} merged jobs of ${range} changed lines`;
}

// The caveats under the chart, only the ones that apply.
export function costNotes(cost: JobCost, live: boolean): string[] {
  const notes = ["An estimate from list prices, not a bill."];
  if (live) notes.push("The agent that is running is not counted yet.");
  if (cost.unpriced > 0) {
    notes.push(`${cost.unpriced} ${plural(cost.unpriced, "run has", "runs have")} no known price.`);
  }
  if (cost.approximate > 0) {
    const verb = plural(cost.approximate, "run is", "runs are");
    notes.push(
      `${cost.approximate} ${verb} approximate, because the log lacks the exact model or output count.`,
    );
  }
  if (cost.skipped > 0) {
    const lines = plural(cost.skipped, "log line", "log lines");
    notes.push(`${cost.skipped} ${lines} could not be read.`);
  }
  return notes;
}
