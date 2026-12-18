// The class strings the three card kinds share, taken from the legacy page.

// The stage colour and gutter width of a card. A waiting plan has a hairline gutter.
export const STAGE_CARD: Record<string, string> = {
  spec: "[--gutter:1px] [--stage:var(--untested)]",
  build: "[--gutter:4px] [--stage:var(--primary)]",
  review: "[--gutter:4px] [--stage:var(--primary)]",
  approve: "[--gutter:4px] [--stage:var(--primary)]",
  merged: "[--gutter:4px] [--stage:var(--success)]",
  "needs-human": "[--gutter:4px] [--stage:var(--attention)] border-attention",
};

export const CARD =
  "relative overflow-hidden rounded-lg border bg-background py-[0.7rem] pr-[0.8rem] pb-[0.75rem] pl-[1.1rem] [overflow-wrap:anywhere] before:absolute before:inset-y-0 before:left-0 before:w-(--gutter) before:bg-(--stage) before:content-['']";

export const HEAD = "flex flex-wrap items-center gap-x-2 gap-y-[0.15rem] text-[11.5px]";
export const JOB_ID = "whitespace-nowrap rounded-[3px] bg-muted px-1.5 py-px font-semibold";
export const JOB_DATE = "ml-auto flex-none whitespace-nowrap text-muted-foreground";
export const FEATURE = "mt-2 mb-[0.2rem] font-medium text-[14px] leading-[1.35]";
export const META =
  "mt-[0.45rem] flex flex-wrap items-center gap-x-[0.9rem] text-[12px] text-muted-foreground";

// The pill of a series, a plan count or a spec id.
export const SERIES =
  "whitespace-nowrap rounded-full border px-1.5 py-px font-medium text-muted-foreground";
// The small lower-case tags for the provider and the issue.
export const TAG =
  "h-[1.1rem] whitespace-nowrap rounded-full border px-[0.4rem] font-medium text-[10.5px] text-muted-foreground lowercase leading-[calc(1.1rem-2px)]";
export const CHIP =
  "h-5 whitespace-nowrap rounded-full border px-2 font-medium text-[11.5px] text-muted-foreground leading-[calc(1.25rem-2px)]";

// A section under a divider, as the plan, tasks, agents, facts and warning boxes.
export const DIVIDED = "mt-[0.65rem] border-t pt-2 text-[12px]";
export const SUMMARY =
  "cursor-pointer rounded-[3px] text-muted-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary";
export const SUMMARY_SUM = "ml-[0.4rem] text-foreground";
