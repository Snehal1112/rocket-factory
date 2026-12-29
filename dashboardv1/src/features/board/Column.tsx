import { useRef, useState } from "react";
import type { Job, SpecCard } from "@/api/types";
import { DraftCardView } from "@/features/cards/DraftCard";
import { type CardAction, JobCard } from "@/features/cards/JobCard";
import { SpecCardView } from "@/features/cards/SpecCard";
import { type Column as ColumnView, lanePage } from "@/lib/board";
import { LanePager } from "./LanePager";

type Props = {
  column: ColumnView;
  now: number;
  specs?: SpecCard[];
  onAction?: (action: CardAction, job: Job) => void;
  onPark: (jobId: string) => void;
  onCost: (jobId: string) => void;
  onChanges: (jobId: string) => void;
};

// One stage of the board: its heading, a count of every card and one page of the cards.
export function Column({ column, now, specs, onAction, onPark, onCost, onChanges }: Props) {
  // The page the user chose. It stays when the lane shrinks, so the lane can grow back to it.
  const [page, setPage] = useState(1);
  const heading = useRef<HTMLHeadingElement>(null);
  const shown = lanePage(column, page);
  const pager = (place: "top" | "bottom") => (
    <LanePager
      lane={column.title}
      place={place}
      page={shown.page}
      pages={shown.pages}
      onPage={(next) => {
        setPage(next);
        if (place === "bottom") {
          heading.current?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
        }
      }}
    />
  );
  return (
    <section className="min-w-0 rounded-lg border bg-card/50 p-3">
      <h2
        ref={heading}
        className="mb-2 flex scroll-mt-4 items-baseline gap-2 text-sm font-semibold"
      >
        <span data-title="">{column.title}</span>
        {column.sub ? (
          <span className="font-normal text-muted-foreground text-xs">{column.sub}</span>
        ) : null}
        <span className="ml-auto rounded-full bg-muted px-2 text-xs">{column.count}</span>
      </h2>
      {pager("top")}
      <div className="grid gap-[0.6rem]">
        {column.count === 0 ? <p className="text-muted-foreground">Nothing here</p> : null}
        {shown.drafts.map((draft) => (
          <DraftCardView key={draft.slug} draft={draft} />
        ))}
        {shown.cards.map((card) =>
          card.kind === "job" ? (
            <JobCard
              key={`job-${card.job.id}`}
              job={card.job}
              now={now}
              specs={specs}
              onAction={onAction}
              onPark={onPark}
              onCost={onCost}
              onChanges={onChanges}
            />
          ) : (
            <SpecCardView key={`spec-${card.spec.series_id}`} spec={card.spec} />
          ),
        )}
      </div>
      {pager("bottom")}
    </section>
  );
}
