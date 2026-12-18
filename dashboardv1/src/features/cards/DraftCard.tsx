import type { DraftCard } from "@/api/types";
import { CopyChip } from "@/features/commands/CopyChip";
import { formatAge, formatStamp } from "@/lib/format";
import { cn } from "@/lib/utils";
import {
  CARD,
  FEATURE,
  HEAD,
  JOB_DATE,
  JOB_ID,
  META,
  STAGE_CARD,
  SUMMARY,
  TAG,
} from "./parts/styles";

const DRAFT_STAGES: Record<string, string> = {
  interviewing: "Interviewing",
  "writing-spec": "Writing the spec",
  "writing-plans": "Writing plans",
  "drafting-from-issue": "Drafting from issue",
  "draft-failed": "Draft failed",
};

// One card for an interview draft. It shows copyable commands only: the page never acts on a draft.
export function DraftCardView({ draft }: { draft: DraftCard }) {
  const stage = Object.hasOwn(DRAFT_STAGES, draft.stage) ? DRAFT_STAGES[draft.stage] : draft.stage;
  const fromIssue = Number.isInteger(draft.issue) && (draft.issue ?? 0) > 0;
  return (
    <article data-draft={draft.slug} className={cn(CARD, STAGE_CARD.spec, "border-dashed")}>
      <header className={HEAD}>
        <span className={JOB_ID}>{draft.slug}</span>
        <span className="font-medium text-muted-foreground">Draft</span>
        {fromIssue ? <span className={TAG}>issue #{draft.issue}</span> : null}
        {draft.stale ? (
          <span className="h-5 whitespace-nowrap rounded-full border border-attention bg-attention-wash px-2 font-medium text-[11.5px] text-attention leading-[calc(1.25rem-2px)]">
            stale
          </span>
        ) : null}
        <time className={JOB_DATE} title="Last change">
          {formatStamp(draft.updated_at) || draft.created}
        </time>
      </header>
      <p className={FEATURE}>{draft.feature}</p>
      <div className={META}>
        <span className="font-medium">{stage}</span>
        {draft.note ? <span>{draft.note}</span> : null}
        <span>{formatAge(draft.seconds_since_update)} since the last change</span>
      </div>
      {draft.detail ? (
        <details className="mt-[0.65rem] border-t pt-2 text-[12px]">
          <summary className={SUMMARY}>Why</summary>
          <p className="mt-[0.65rem] mb-[0.3rem] whitespace-pre-wrap font-medium text-attention">
            {draft.detail}
          </p>
          {draft.detail_file ? (
            <p className="m-0 grid gap-[0.3rem] [&>button]:block">
              <CopyChip command={draft.detail_file} />
            </p>
          ) : null}
        </details>
      ) : null}
      <p className="mt-[0.6rem] grid gap-[0.3rem] [&>button]:block">
        {fromIssue ? null : <CopyChip command={`factory spec resume ${draft.slug}`} />}
        <CopyChip command={`factory cancel ${draft.slug}`} />
        {draft.spec_file ? <CopyChip command={draft.spec_file} /> : null}
      </p>
    </article>
  );
}
