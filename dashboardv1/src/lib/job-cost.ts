import type { JobCost } from "@/api/types";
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

function runBars(runs: Run[]): CostBar[] {
  return runs.map((run, index) => {
    const n = index + 1;
    const micro = run.micro_usd ? splitTotal(run.micro_usd) : null;
    const text = micro === null ? NO_PRICE : `${run.approximate ? "~" : ""}${formatUsd(micro)}`;
    return {
      key: `run-${n}`,
      label: `${n} R${run.round} ${roleName(run.role)}`,
      micro,
      text,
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
