import type { DraftCard, Job, SpecCard } from "@/api/types";

export type Stage = { key: string; title: string; sub: string };

export const STAGES: Stage[] = [
  { key: "spec", title: "Spec", sub: "Planned in your session" },
  { key: "build", title: "Build", sub: "Builder writes the code" },
  { key: "review", title: "Review", sub: "Checks run, then one reviewer" },
  { key: "approve", title: "Approve", sub: "Merging the reviewed commit" },
  { key: "merged", title: "Merged", sub: "Landed on main" },
  { key: "needs-human", title: "Needs human", sub: "Waiting for your call" },
];

// The left border colour of a card, by stage.
export const STAGE_BORDER: Record<string, string> = {
  spec: "border-l-untested",
  build: "border-l-attention",
  review: "border-l-primary",
  approve: "border-l-primary",
  merged: "border-l-success",
  "needs-human": "border-l-destructive",
};

export const MERGED_LIMIT = 10;
export const STRAY_KEY = "unknown";

const ROLES = ["format", "lint", "security", "ux", "ui", "code"];
const MIN_PIPS = 2;
const MAX_PIPS = 6;
const TASK_STATUSES = ["pending", "active", "review", "done"] as const;

export type TaskStatus = (typeof TASK_STATUSES)[number];

export type Card = { kind: "spec"; spec: SpecCard } | { kind: "job"; job: Job };

export type Column = Stage & {
  // Every card of the stage, also those the limit hides.
  count: number;
  drafts: DraftCard[];
  cards: Card[];
};

// The roles that review this job, in the usual order. A job with no review state shows the one
// review that will run.
export function reviewRoles(job: Pick<Job, "reviews"> | undefined): string[] {
  const have = Object.keys(job?.reviews ?? {});
  const known = ROLES.filter((role) => have.includes(role));
  return known.length ? known : ["code"];
}

// The provider chip text, or null when the job has no provider.
export function providerLabel(job: Pick<Job, "provider"> | undefined): string | null {
  return job?.provider ? job.provider : null;
}

export function taskStatus(task: { status?: string }): TaskStatus {
  return TASK_STATUSES.find((status) => status === task.status) ?? "pending";
}

// One flag per pip: on for a finished round. At least two are drawn and at most `max` are on.
export function roundPips(round: number, max: number = MAX_PIPS): boolean[] {
  const done = Math.min(Math.max(Number(round) || 0, 0), max);
  const drawn = Math.max(done, MIN_PIPS);
  return Array.from({ length: drawn }, (_, i) => i < done);
}

type Dated = { card: Card; since: number };

// The cards of the board, one column per stage, then a stray column for an unknown stage. Each
// column is newest first by `stage_since`, and drafts stay first in the spec column.
export function groupByStage(jobs: Job[], specs: SpecCard[], drafts: DraftCard[]): Column[] {
  const known = new Set(STAGES.map((stage) => stage.key));
  const dated = (inColumn: (stage: string) => boolean): Dated[] => [
    ...specs
      .filter((spec) => inColumn(spec.stage))
      .map((spec): Dated => ({ card: { kind: "spec", spec }, since: spec.stage_since })),
    ...jobs
      .filter((job) => inColumn(job.stage))
      .map((job): Dated => ({ card: { kind: "job", job }, since: job.stage_since })),
  ];
  // Reversing first makes the stable sort put the later entry first on ties.
  const newestFirst = (items: Dated[]): Card[] =>
    items
      .reverse()
      .sort((a, b) => b.since - a.since)
      .map((item) => item.card);

  const columns = STAGES.map((stage): Column => {
    const own = stage.key === "spec" ? drafts : [];
    const sorted = newestFirst(dated((key) => key === stage.key));
    return {
      ...stage,
      count: own.length + sorted.length,
      drafts: own,
      cards: stage.key === "merged" ? sorted.slice(0, MERGED_LIMIT) : sorted,
    };
  });
  const strays = newestFirst(dated((key) => !known.has(key)));
  if (strays.length) {
    columns.push({
      key: STRAY_KEY,
      title: "Unknown stage",
      sub: "",
      count: strays.length,
      drafts: [],
      cards: strays,
    });
  }
  return columns;
}
