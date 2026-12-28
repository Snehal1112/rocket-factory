import { useState } from "react";
import type { Job, StateView } from "@/api/types";
import type { CardAction } from "@/features/cards/JobCard";
import { groupByStage, MERGED_LIMIT, STRAY_KEY } from "@/lib/board";
import { plural } from "@/lib/format";
import { Column } from "./Column";
import { Summary } from "./Summary";

type Props = {
  state: StateView;
  // The project the buttons act on. Without one the cards have no buttons.
  project: string | null;
  onAction: (action: CardAction, job: Job) => void;
  onPark: (jobId: string) => void;
  onCost: (jobId: string) => void;
};

// The summary line and the columns, one per stage, with a stray column for an unknown stage.
export function Board({ state, project, onAction, onPark, onCost }: Props) {
  const [mergedLimit, setMergedLimit] = useState(MERGED_LIMIT);
  const columns = groupByStage(state.jobs, state.specs, state.drafts, mergedLimit);
  const strays = columns.find((column) => column.key === STRAY_KEY)?.count ?? 0;
  return (
    <>
      <Summary state={state} />
      <div className="mt-4 overflow-x-auto pb-2">
        <div className="grid grid-cols-[repeat(6,minmax(17rem,1fr))] items-start gap-3">
          {columns.map((column) => (
            <Column
              key={column.key}
              column={column}
              now={state.generated_at}
              specs={state.specs}
              onAction={project === null ? undefined : onAction}
              onPark={onPark}
              onCost={onCost}
              onMore={() => setMergedLimit((shown) => shown + MERGED_LIMIT)}
            />
          ))}
        </div>
      </div>
      {strays > 0 ? (
        <p className="mt-3 text-attention">
          {strays} {plural(strays, "job", "jobs")} with an unknown stage
        </p>
      ) : null}
    </>
  );
}
