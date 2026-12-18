import type { Job } from "@/api/types";

export const GATE_STATES = [
  "pass",
  "fail",
  "note",
  "waived",
  "skipped",
  "running",
  "waiting",
  "interrupted",
  "not-reached",
] as const;
export const GATE_GROUPS = ["spec", "start", "build", "checks", "review", "merge"];
const GATE_TOTAL = 18;

export type GateState = (typeof GATE_STATES)[number];
export type Gate = NonNullable<Job["gates"]>["list"][number];
export type GateGroup = { name: string; gates: Gate[] };

// An unknown state reads as not reached.
export function gateState(gate: Pick<Gate, "state">): GateState {
  return GATE_STATES.find((state) => state === gate.state) ?? "not-reached";
}

export function gateLabel(key: string): string {
  return key.replace(/-/g, " ");
}

// The tooltip of a mark: the gate name and its detail, or its state when there is no detail.
export function gateTitle(gate: Gate): string {
  const detail =
    gate.state === "not-reached" || !gate.detail ? gateState(gate).replace("-", " ") : gate.detail;
  return `${gateLabel(gate.gate)}: ${detail}`;
}

// The gates of the job in server order, grouped by stage. Empty without a record.
export function gateGroups(job: Pick<Job, "gates">): GateGroup[] {
  const list = job.gates?.list ?? [];
  return GATE_GROUPS.map((name) => ({
    name,
    gates: list.filter((gate) => gate.stage === name),
  })).filter((group) => group.gates.length > 0);
}

// The text at the right end of the strip.
export function gateSummary(job: Pick<Job, "gates" | "stage" | "cancelled">): string {
  if (job.cancelled === true) return "cancelled";
  const list = job.gates?.list ?? [];
  const stopped = job.gates?.stopped_at;
  if (job.stage === "needs-human" && stopped) return `stopped at ${stopped}`;
  if (job.stage === "merged") {
    const count = (...states: GateState[]) =>
      list.filter((gate) => states.includes(gateState(gate))).length;
    const notes = count("note", "waived");
    const parts: [number, string][] = [
      [count("pass"), "passed"],
      [count("fail"), "failed"],
      [notes, notes === 1 ? "note" : "notes"],
      [count("skipped"), "skipped"],
    ];
    return parts
      .filter(([n]) => n > 0)
      .map(([n, word]) => `${n} ${word}`)
      .join(" · ");
  }
  return `${list.filter((gate) => gateState(gate) !== "not-reached").length} / ${GATE_TOTAL}`;
}
