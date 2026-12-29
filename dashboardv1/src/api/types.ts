import type { z } from "zod";
import type {
  budgetSchema,
  changedFileSchema,
  changeMessageSchema,
  changesSchema,
  costSummarySchema,
  costsSchema,
  draftCardSchema,
  jobCostSchema,
  jobSchema,
  parkSchema,
  projectSchema,
  specCardSchema,
  stateSchema,
  versionSchema,
} from "./schemas";

export type StateView = z.output<typeof stateSchema>;
export type Job = z.output<typeof jobSchema>;
export type SpecCard = z.output<typeof specCardSchema>;
export type DraftCard = z.output<typeof draftCardSchema>;
export type ParkView = z.output<typeof parkSchema>;
export type JobCost = z.output<typeof jobCostSchema>;
export type CostSummary = z.output<typeof costSummarySchema>;
export type Changes = z.output<typeof changesSchema>;
export type ChangedFile = z.output<typeof changedFileSchema>;
export type ChangeMessage = z.output<typeof changeMessageSchema>;
export type Project = z.output<typeof projectSchema>;
export type BudgetUsage = z.output<typeof budgetSchema>;
export type VersionReply = z.output<typeof versionSchema>;
export type CostsView = z.output<typeof costsSchema>;

export type Mode = "root" | "home";
