import { jobSchema } from "@/api/schemas";
import type { Job } from "@/api/types";

// A job as the server sends it, with the given fields on top of a bare build job.
export function makeJob(overrides: Record<string, unknown> = {}): Job {
  return jobSchema.parse({ id: "001", stage: "build", stage_since: 100, ...overrides });
}

const GATE_ORDER: [string, string][] = [
  ["spec-check", "spec"],
  ["spec-review", "spec"],
  ["series", "start"],
  ["machine", "start"],
  ["builder-guard", "build"],
  ["builder", "build"],
  ["checks", "checks"],
  ["format", "checks"],
  ["lint", "checks"],
  ["no-checks", "checks"],
  ["no-tests", "checks"],
  ["budget", "review"],
  ["diff-cap", "review"],
  ["review", "review"],
  ["risk", "review"],
  ["final-gate", "merge"],
  ["merge", "merge"],
  ["approve", "merge"],
];

// The 18 gate rows in card order, not reached except for the given states.
export function gatesOf(states: Record<string, string> = {}, stoppedAt: string | null = null) {
  const list = GATE_ORDER.map(([gate, stage]) => {
    const state = states[gate] ?? "not-reached";
    const reached = state !== "not-reached";
    return {
      gate,
      stage,
      state,
      detail: reached ? `${gate} detail` : "",
      round: reached ? 1 : 0,
      history: "",
    };
  });
  return { list, stopped_at: stoppedAt };
}
