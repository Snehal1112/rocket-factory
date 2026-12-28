import type { Job, SpecCard } from "@/api/types";
import { DraftCardView } from "@/features/cards/DraftCard";
import { type CardAction, JobCard } from "@/features/cards/JobCard";
import { SpecCardView } from "@/features/cards/SpecCard";
import type { Column as ColumnView } from "@/lib/board";

type Props = {
  column: ColumnView;
  now: number;
  specs?: SpecCard[];
  onAction?: (action: CardAction, job: Job) => void;
  onPark: (jobId: string) => void;
  onCost: (jobId: string) => void;
};

// One stage of the board: its heading, a count of every card and the cards the limit leaves.
export function Column({ column, now, specs, onAction, onPark, onCost }: Props) {
  return (
    <section className="min-w-0 rounded-lg border bg-card/50 p-3">
      <h2 className="mb-2 flex items-baseline gap-2 text-sm font-semibold">
        <span data-title="">{column.title}</span>
        {column.sub ? (
          <span className="font-normal text-muted-foreground text-xs">{column.sub}</span>
        ) : null}
        <span className="ml-auto rounded-full bg-muted px-2 text-xs">{column.count}</span>
      </h2>
      <div className="grid gap-[0.6rem]">
        {column.count === 0 ? <p className="text-muted-foreground">Nothing here</p> : null}
        {column.drafts.map((draft) => (
          <DraftCardView key={draft.slug} draft={draft} />
        ))}
        {column.cards.map((card) =>
          card.kind === "job" ? (
            <JobCard
              key={`job-${card.job.id}`}
              job={card.job}
              now={now}
              specs={specs}
              onAction={onAction}
              onPark={onPark}
              onCost={onCost}
            />
          ) : (
            <SpecCardView key={`spec-${card.spec.series_id}`} spec={card.spec} />
          ),
        )}
      </div>
    </section>
  );
}
