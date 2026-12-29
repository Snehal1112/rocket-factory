import { budgetSchema } from "@/api/schemas";

export type BudgetLevel = "none" | "ok" | "warn" | "stop";

function count(value: number): string {
  return String(Math.floor(value)).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
}

// "2026-10-18 00:00 UTC" from an RFC 3339 time, or "" when it is not a time.
export function utcText(value: unknown): string {
  if (typeof value !== "string") return "";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "";
  return `${date.toISOString().slice(0, 16).replace("T", " ")} UTC`;
}

// The daily budget strip from a usage reply. The text holds numbers and fixed words only.
export function budgetStrip(usage: unknown): { text: string; level: BudgetLevel } {
  const none = { text: "", level: "none" as const };
  const budget = budgetSchema.safeParse(usage).data?.dailyBudget;
  if (!budget) return none;
  const { limit, used } = budget;
  if (!Number.isFinite(limit) || !Number.isFinite(used) || limit <= 0 || used < 0) return none;
  const percent = Math.floor((used * 100) / limit);
  const reset = utcText(budget.resetsAt);
  if (used >= limit) {
    const until = reset ? ` until ${reset}` : "";
    return {
      text: `Daily budget used up: ${count(used)} of ${count(limit)} tokens. New runs are waiting${until}.`,
      level: "stop",
    };
  }
  const level = used * 100 >= limit * 80 ? "warn" : "ok";
  const resets = reset ? `, resets ${reset}` : "";
  return {
    text: `Daily budget: ${count(used)} of ${count(limit)} tokens used (${percent}%)${resets}.`,
    level,
  };
}

// A version is shown only when it looks like one, so a strange reply never reaches the header.
export function versionText(value: unknown): string | null {
  return typeof value === "string" && /^[0-9A-Za-z.+-]{1,32}$/.test(value) ? value : null;
}

// The header version. The text names the version that runs the jobs: factoryd's in home mode, else
// the dashboard's. The title lists every version and why one is missing.
export function versionLabel(reply: unknown): { text: string; title: string; warn: boolean } {
  const none = { text: "", title: "", warn: false };
  if (!reply || typeof reply !== "object") return none;
  const fields = reply as Record<string, unknown>;
  const dashboard = versionText(fields.dashboard);
  if (!dashboard) return none;
  const factoryd = versionText(fields.factoryd);
  const factory = versionText(fields.factory);
  const parts = [`dashboard ${dashboard}`];
  if (factoryd) parts.push(`factoryd ${factoryd}`);
  if (factory) parts.push(`factory ${factory}`);
  const known = [dashboard, factoryd, factory].filter((v): v is string => v !== null);
  const warn = known.some((v) => v !== known[0]);
  const notes: string[] = [];
  if (warn) notes.push("The versions differ. Restart factoryd and the dashboard after an update.");
  if (typeof fields.factoryError === "string") notes.push(`factory: ${fields.factoryError}`);
  if (typeof fields.apiError === "string") notes.push(fields.apiError);
  const title = [parts.join(", "), ...notes].join("\n");
  return { text: `v${factoryd || dashboard}`, title, warn };
}

// A short age such as "3m", "1h 05m" or "2d". A bad number reads as "0s".
export function formatAge(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "0s";
  if (seconds < 60) return `${Math.floor(seconds)}s`;
  if (seconds < 3600) return `${Math.floor(seconds / 60)}m`;
  if (seconds < 86400) {
    const hours = Math.floor(seconds / 3600);
    const minutes = Math.floor((seconds % 3600) / 60);
    return `${hours}h ${String(minutes).padStart(2, "0")}m`;
  }
  return `${Math.floor(seconds / 86400)}d`;
}

// Local date and time as YYYY-MM-DD HH:MM, empty unless ts is a finite number above 0.
export function formatStamp(ts: number): string {
  if (typeof ts !== "number" || !Number.isFinite(ts) || ts <= 0) return "";
  const date = new Date(ts * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  const day = `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
  return `${day} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

// Local time as HH:MM:SS, or dashes for a missing or bad time.
export function clock(ts: number): string {
  if (typeof ts !== "number" || !Number.isFinite(ts)) return "--:--:--";
  return new Date(ts * 1000).toTimeString().slice(0, 8);
}

// Token counts as "950", "280K" or "1.5M". A bad count reads as "0".
export function formatTokens(count: number): string {
  const n = Number(count);
  if (!Number.isFinite(n) || n < 0) return "0";
  if (n >= 1e6) return `${Number((n / 1e6).toFixed(1))}M`;
  if (n >= 1e3) return `${Math.round(n / 1e3)}K`;
  return String(Math.round(n));
}

// A whole number with a comma between thousands, such as 1,834.
export function thousands(value: number): string {
  return value.toLocaleString("en-US");
}

export function plural(count: number, one: string, many: string): string {
  return count === 1 ? one : many;
}

export function truncate(text: string, max: number): string {
  const value = String(text ?? "");
  return value.length > max ? `${value.slice(0, max - 1)}…` : value;
}

export function shortType(agentType: string): string {
  return String(agentType || "agent").replace(/^factory-/, "");
}

const AGENT_STATUSES = ["running", "stale", "done"] as const;
const SNIPPET_CUT = 300;
const SNIPPET_MAX = 400;

export type AgentStatus = (typeof AGENT_STATUSES)[number];

// The driver keeps only the last 300 characters of a message, so a long one starts in the middle of
// a word. Drop the broken word and mark the cut.
export function cleanSnippet(text: string): string {
  if (text.length < SNIPPET_CUT) return text;
  const space = text.search(/\s/);
  return space < 0 ? `… ${text}` : `… ${text.slice(space).trim()}`;
}

type AgentInput = {
  agent_type: string;
  status: string;
  started_ts: number;
  ended_ts?: number | null;
  last_tool?: string | null;
  last_target?: string | null;
  last_message?: string | null;
  tool_count: number;
};

// An unknown status reads as done.
export function agentStatus(status: string): AgentStatus {
  return AGENT_STATUSES.find((known) => known === status) ?? "done";
}

// The words of one agent line. A running or stale agent shows its last tool, a finished one its
// last message.
export function agentView(agent: AgentInput, now: number) {
  const status = agentStatus(agent.status);
  let detail = "";
  if (status !== "done" && agent.last_tool) {
    detail = agent.last_target ? `${agent.last_tool} ${agent.last_target}` : agent.last_tool;
  } else if (status === "done" && agent.last_message) {
    detail = truncate(cleanSnippet(agent.last_message), SNIPPET_MAX);
  }
  const end = agent.ended_ts || now;
  const valid =
    Number.isFinite(agent.started_ts) && Number.isFinite(end) && end >= agent.started_ts;
  return {
    status,
    kind: shortType(agent.agent_type),
    span: valid ? formatAge(end - agent.started_ts) : "",
    count: agent.tool_count
      ? `${agent.tool_count} ${plural(agent.tool_count, "tool", "tools")}`
      : "",
    detail,
  };
}

export type HeaderStatus = { level: "ok" | "warn" | "error"; text: string };

// The status pill: unreachable on error, the board's own error while stale, live, else connecting.
export function headerStatus(
  state: { board_error?: string | null; generated_at: number } | undefined,
  error: boolean,
  lastOk: number | null,
): HeaderStatus {
  if (error) {
    const since = lastOk ? `, last update ${clock(lastOk)}` : "";
    return { level: "error", text: `Server unreachable${since}` };
  }
  if (state?.board_error) return { level: "warn", text: state.board_error };
  if (state) return { level: "ok", text: `Live, updated ${clock(state.generated_at)}` };
  return { level: "warn", text: "Connecting" };
}

// The screen reader text for the header: short while all is well, else the header text.
export function announcement(header: { level: string; text: string }): string {
  return header.level === "ok" ? "Dashboard is live" : header.text;
}
