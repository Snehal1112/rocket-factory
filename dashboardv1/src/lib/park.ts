const PARK_LABEL: Record<string, string> = {
  "checks-failed": "Checks failed",
  "changes-remain": "Changes remain",
  "risky-diff": "Risky diff",
  "diff-too-large": "Diff too large",
  "budget-stopped": "Budget stopped",
  "builder-stopped": "Builder stopped",
  "builder-blocked": "Builder blocked",
  "builder-tampered": "Builder changed a job file",
  "builder-committed": "Builder committed",
  "nothing-changed": "Nothing changed",
  "commit-failed": "Commit failed",
  "no-checks": "No checks ran",
  "no-tests": "No tests added",
  "review-failed": "Review failed",
  "series-waiting": "Waiting for the earlier plan",
  "machine-waiting": "Waiting for the machine",
  "setup-failed": "Setup failed",
  other: "Needs a human",
};

export const PARK_RED = [
  "checks-failed",
  "changes-remain",
  "builder-stopped",
  "builder-blocked",
  "builder-tampered",
  "commit-failed",
  "setup-failed",
];

// A line that starts with an error word, ends a failed test, or reports a panic is a line that matters.
export const PARK_HIT = /^\s*(error|FAIL|\[blocker\])|\sFAILED\s*$|panicked at/;

export function parkKindLabel(kind: string): string {
  return PARK_LABEL[kind] ?? PARK_LABEL.other;
}

// The chip colour: red for the kinds that need code work, amber for the rest.
export function parkKindClass(kind: string): "chip-changes" | "chip-warn" {
  return PARK_RED.includes(kind) ? "chip-changes" : "chip-warn";
}

export type MarkedLine = { text: string; hit: boolean };

// Splits park text into lines and marks the ones that matter. The empty line after a trailing
// newline is dropped.
export function markLines(text: string): MarkedLine[] {
  const lines = text.split("\n");
  if (lines.length > 1 && lines[lines.length - 1] === "") lines.pop();
  return lines.map((line) => ({ text: line, hit: PARK_HIT.test(line) }));
}
