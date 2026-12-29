import { z } from "zod";

// The page runs under a CSP without `unsafe-eval`. Zod's probe for `new Function` would be reported
// as a violation, so it is switched off.
z.config({ jitless: true });

// A bad optional value is dropped, never thrown.
const lenient = <T extends z.ZodType>(schema: T) => schema.optional().catch(undefined);

// A bad list entry is dropped one by one, and a value that is no list gives an empty list.
const lenientList = <T extends z.ZodType>(schema: T) =>
  z
    .array(z.unknown())
    .catch([])
    .transform((items) =>
      items.flatMap((item) => {
        const parsed = schema.safeParse(item);
        return parsed.success ? [parsed.data as z.output<T>] : [];
      }),
    );

const text = z.string();
const count = z.number().catch(0);

export const tokensSchema = z.object({ weighted: z.number(), raw: z.number().catch(0) });

export const stageEntrySchema = z.object({ stage: text, ts: z.number() });

export const seriesSchema = z.object({
  index: z.number(),
  total: z.number(),
  id: lenient(text),
});

export const lastReviewSchema = z.object({
  round: count,
  verdict: text,
  blockers: count,
  file: text.catch(""),
});

export const estimateSchema = z.object({
  group: text,
  median: z.number(),
  low: z.number(),
  high: z.number(),
  n: count,
  n_approx: count,
});

export const agentSchema = z.object({
  agent_id: text,
  agent_type: text.catch(""),
  status: text.catch(""),
  started_ts: z.number().catch(0),
  ended_ts: lenient(z.number().nullable()),
  last_tool: lenient(z.string().nullable()),
  last_target: lenient(z.string().nullable()),
  last_tool_ts: lenient(z.number().nullable()),
  tool_count: count,
  last_message: lenient(z.string().nullable()),
  cwd: lenient(z.string().nullable()),
  job_id: lenient(z.string().nullable()),
  tokens_weighted: count,
});

export const taskSchema = z.object({
  number: z.number(),
  title: text.catch(""),
  status: text.catch(""),
});

export const planSchema = z.object({
  title: lenient(z.string().nullable()),
  goal: lenient(z.string().nullable()),
  tasks: lenientList(taskSchema),
});

export const stageDurationSchema = z.object({
  stage: text,
  seconds: z.number().catch(0),
  current: z.boolean().catch(false),
});

export const tokenViewSchema = z.object({
  weighted: count,
  raw: count,
  budget: count,
  fraction: count,
  live: z.boolean().catch(false),
});

export const gateSchema = z.object({
  gate: text,
  stage: text.catch(""),
  state: text.catch(""),
  detail: text.catch(""),
  round: count,
  history: text.catch(""),
});

export const gatesSchema = z.object({
  list: lenientList(gateSchema),
  stopped_at: lenient(z.string().nullable()),
});

export const jobSchema = z.object({
  id: text,
  slug: text.catch(""),
  stage: text.catch(""),
  feature: text.catch(""),
  dir: lenient(text),
  created: lenient(text),
  branch: lenient(text),
  head: lenient(text),
  worktree: lenient(z.string().nullable()),
  builder_id: lenient(z.string().nullable()),
  round: count,
  reason: lenient(z.string().nullable()),
  stage_since: z.number().catch(0),
  reviews: z.record(z.string(), z.string()).catch({}),
  stage_history: lenientList(stageEntrySchema),
  series: lenient(seriesSchema),
  tokens: lenient(tokensSchema),
  budget_weighted: lenient(z.number()),
  cancelled: lenient(z.boolean()),
  park_kind: lenient(text),
  park_resume: lenient(text),
  machine_wait: lenient(text),
  park_at: lenient(z.number()),
  park_summary: lenient(text),
  estimate: lenient(estimateSchema),
  intake_issue: lenient(z.number()),
  spec_warning: lenient(text),
  provider: lenient(text),
  last_review: lenient(lastReviewSchema),
  agents: lenientList(agentSchema),
  seconds_in_stage: z.number().catch(0),
  plan: lenient(planSchema.nullable()),
  stage_durations: lenientList(stageDurationSchema),
  token_view: lenient(tokenViewSchema.nullable()),
  has_park: z.boolean().catch(false),
  gates: lenient(gatesSchema.nullable()),
});

export const specPlanRowSchema = z.object({
  job_id: text,
  index: z.number(),
  title: lenient(z.string().nullable()),
  state: text.catch(""),
});

export const specCardSchema = z.object({
  series_id: text,
  title: lenient(z.string().nullable()),
  goal: lenient(z.string().nullable()),
  stage: text,
  stage_since: z.number().catch(0),
  plans: lenientList(specPlanRowSchema),
});

export const draftCardSchema = z.object({
  slug: text,
  feature: text.catch(""),
  stage: text,
  spec_file: lenient(z.string().nullable()),
  created: lenient(text),
  updated_at: z.number().catch(0),
  issue: lenient(z.number()),
  note: lenient(text),
  detail: lenient(text),
  detail_file: lenient(text),
  seconds_since_update: z.number().catch(0),
  stale: z.boolean().catch(false),
});

const spreadSchema = z.object({
  n: count,
  median: count,
  low: count,
  high: count,
});

const roleSplitSchema = z.record(z.string(), z.number()).catch({});

const groupSchema = z.object({
  n: count,
  n_approx: count,
  median: count,
  low: count,
  high: count,
  roles: roleSplitSchema,
  corrected: lenient(spreadSchema.nullable()),
});

const sideSchema = z.object({
  n: count,
  n_approx: count,
  per_line: lenient(spreadSchema.nullable()),
  median_turns: lenient(z.number().nullable()),
  resumed_pct: lenient(z.number().nullable()),
  rework_pct: lenient(z.number().nullable()),
  park_pct: lenient(z.number().nullable()),
});

const groupTrendSchema = z.object({
  before: sideSchema.catch({ n: 0, n_approx: 0 }),
  after: sideSchema.catch({ n: 0, n_approx: 0 }),
  change_pct: lenient(z.number().nullable()),
  verdict: text.catch(""),
});

const markerSchema = z.object({
  names: z.array(text).catch([]),
  from: z.array(text).catch([]),
  cut: text.catch(""),
  groups: z.record(z.string(), groupTrendSchema).catch({}),
});

export const costsSchema = z.object({
  generated_at: z.number().catch(0),
  groups: z.record(z.string(), groupSchema).catch({}),
  roles: roleSplitSchema,
  trend: lenient(
    z.object({
      markers: lenientList(markerSchema),
      warnings: z.array(text).catch([]),
    }),
  ),
});

export const stateSchema = z.object({
  generated_at: z.number().catch(0),
  board_error: lenient(z.string().nullable()),
  jobs: lenientList(jobSchema),
  specs: lenientList(specCardSchema),
  drafts: lenientList(draftCardSchema),
  unassigned_agents: lenientList(agentSchema),
  skipped_lines: count,
  costs: lenient(costsSchema.nullable()),
});

export const partSchema = z.object({
  title: text.catch(""),
  source: text.catch(""),
  text: text.catch(""),
  truncated: z.boolean().catch(false),
});

export const parkSchema = z.object({
  kind: text.catch(""),
  reason: text.catch(""),
  at: count,
  round: count,
  next: z.array(text).catch([]),
  parts: lenientList(partSchema),
  verdict: lenient(text),
  risky: lenient(z.boolean()),
});

// One figure for each of the four token types.
const byTokenType = <T extends z.ZodType>(figure: T) =>
  z.object({ input: figure, cache_write: figure, cache_read: figure, output: figure });

export const costRunSchema = z.object({
  role: text.catch(""),
  round: count,
  provider: text.catch(""),
  model: text.catch(""),
  tokens: byTokenType(count).catch({ input: 0, cache_write: 0, cache_read: 0, output: 0 }),
  // A price that does not parse reads as no price, never as zero dollars.
  micro_usd: byTokenType(z.number()).nullable().catch(null),
  approximate: z.boolean().catch(false),
  // The fields below are missing in a reply of an older server, and null when the log lacks them.
  secs: lenient(z.number().nullable()),
  turns: lenient(z.number().nullable()),
  start_ctx: lenient(z.number().nullable()),
  end_ctx: lenient(z.number().nullable()),
  resumed: lenient(z.boolean().nullable()),
  stop: lenient(z.string().nullable()),
});

// A figure that is null when nothing records it, and when the reply holds something else.
const figure = z.number().nullable().catch(null);

export const costSummarySchema = z.object({
  lines: figure,
  runs: figure,
  rounds: figure,
  turns: figure,
  secs: figure,
  builder_micro_usd: figure,
  reviewer_micro_usd: figure,
  security_micro_usd: figure,
  total_micro_usd: figure,
});

export const costTypicalSchema = costSummarySchema.extend({
  jobs: count,
  min_lines: figure,
  max_lines: figure,
});

export const costSetbackSchema = z.object({
  gate: text.catch(""),
  round: count,
  detail: text.catch(""),
});

export const jobCostSchema = z.object({
  runs: lenientList(costRunSchema),
  summary: lenient(costSummarySchema),
  typical: lenient(costTypicalSchema.nullable()),
  setbacks: lenientList(costSetbackSchema).optional(),
  total_micro_usd: count,
  unpriced: count,
  approximate: count,
  skipped: count,
});

export const changedFileSchema = z.object({
  path: text,
  old_path: lenient(z.string().nullable()),
  status: text.catch("modified"),
  added: count,
  removed: count,
  binary: z.boolean().catch(false),
  patch: text.catch(""),
  cut: z.boolean().catch(false),
});

export const changeMessageSchema = z.object({ subject: text, body: text.catch("") });

export const changesSchema = z.object({
  source: text.catch(""),
  commit: lenient(z.string().nullable()),
  files: lenientList(changedFileSchema),
  omitted: count,
  // An older server sends none.
  messages: lenientList(changeMessageSchema),
});

export const projectSchema = z.object({
  name: text,
  status: text.catch("ready"),
  reason: lenient(z.string().nullable()),
});

export const projectsSchema = lenientList(projectSchema);

export const budgetSchema = z.object({
  days: lenient(z.number()),
  dailyBudget: lenient(
    z.object({
      limit: z.number(),
      used: z.number(),
      resetsAt: lenient(text),
    }),
  ),
});

export const versionSchema = z.object({
  dashboard: lenient(text),
  factoryd: lenient(text),
  factory: lenient(text),
  factoryError: lenient(text),
  apiError: lenient(text),
});

// A reply that is no object at all is an empty view.
export function parseObject<T extends z.ZodType>(schema: T, input: unknown): z.output<T> {
  const isObject = input !== null && typeof input === "object" && !Array.isArray(input);
  return schema.parse(isObject ? input : {});
}

export function parseState(input: unknown): z.output<typeof stateSchema> {
  return parseObject(stateSchema, input);
}
