import type { DraftCard } from "@/api/types";
import { CopyChip } from "@/features/commands/CopyChip";
import { formatAge, formatStamp } from "@/lib/format";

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
    <article
      data-draft={draft.slug}
      className="rounded-lg border border-l-4 border-l-untested bg-card p-3"
    >
      <header className="flex flex-wrap items-baseline gap-2 text-xs text-muted-foreground">
        <span className="font-semibold text-foreground">{draft.slug}</span>
        <span>Draft</span>
        {fromIssue ? (
          <span className="rounded-full bg-muted px-1.5 text-[10.5px] lowercase">
            issue #{draft.issue}
          </span>
        ) : null}
        {draft.stale ? (
          <span className="rounded-full bg-attention-wash px-1.5 text-attention">stale</span>
        ) : null}
        <time className="ml-auto" title="Last change">
          {formatStamp(draft.updated_at) || draft.created}
        </time>
      </header>
      <p className="mt-1 font-semibold [overflow-wrap:anywhere]">{draft.feature}</p>
      <div className="mt-2 flex flex-wrap items-baseline gap-2 text-xs text-muted-foreground">
        <span className="font-semibold text-foreground">{stage}</span>
        {draft.note ? <span>{draft.note}</span> : null}
        <span>{formatAge(draft.seconds_since_update)} since the last change</span>
      </div>
      {draft.detail ? (
        <details className="mt-2">
          <summary className="cursor-pointer text-xs text-muted-foreground">Why</summary>
          <p className="mt-1 [overflow-wrap:anywhere]">{draft.detail}</p>
          {draft.detail_file ? (
            <p className="mt-1">
              <CopyChip command={draft.detail_file} />
            </p>
          ) : null}
        </details>
      ) : null}
      <p className="mt-2 flex flex-wrap gap-1.5">
        {fromIssue ? null : <CopyChip command={`factory spec resume ${draft.slug}`} />}
        <CopyChip command={`factory cancel ${draft.slug}`} />
        {draft.spec_file ? <CopyChip command={draft.spec_file} /> : null}
      </p>
    </article>
  );
}
