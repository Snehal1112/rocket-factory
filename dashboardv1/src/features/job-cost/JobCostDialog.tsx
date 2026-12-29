import { useState } from "react";
import { useJobCost } from "@/api/hooks";
import type { JobCost } from "@/api/types";
import { type CostView, costBars, costNotes } from "@/lib/job-cost";
import { Button } from "@/ui/button";
import { Dialog } from "@/ui/dialog";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/ui/tabs";
import { CostChart } from "./CostChart";
import { CostCompare, CostHeader } from "./CostCompare";
import { CostRuns, CostSetbacks } from "./CostRuns";

type Props = {
  project: string | null;
  jobId: string;
  // True while an agent of the job runs. Its tokens are not in the log yet.
  live: boolean;
  onClose: () => void;
};

const VIEWS: { value: CostView; tab: string; label: string }[] = [
  { value: "run", tab: "By run", label: "Cost by run" },
  { value: "role", tab: "By role", label: "Cost by role" },
  { value: "type", tab: "By token type", label: "Cost by token type" },
];

function isCostView(value: string): value is CostView {
  return VIEWS.some((view) => view.value === value);
}

function Body({ cost, live }: { cost: JobCost; live: boolean }) {
  const [view, setView] = useState<CostView>("run");
  const bars = costBars(cost, view);
  const current = VIEWS.find((item) => item.value === view) ?? VIEWS[0];
  return (
    <>
      <CostHeader cost={cost} />
      <CostCompare cost={cost} />
      <Tabs
        value={view}
        onValueChange={(value) => isCostView(value) && setView(value)}
        className="mt-3"
      >
        <TabsList>
          {VIEWS.map((item) => (
            <TabsTrigger key={item.value} value={item.value}>
              {item.tab}
            </TabsTrigger>
          ))}
        </TabsList>
        <TabsContent value={view} className="overflow-x-auto">
          {bars.length === 0 ? (
            <p className="py-3 text-muted-foreground">No price for this job.</p>
          ) : (
            <CostChart bars={bars} label={current.label} />
          )}
        </TabsContent>
      </Tabs>
      {cost.summary ? <CostRuns runs={cost.runs} /> : null}
      <CostSetbacks setbacks={cost.setbacks} />
      <div className="mt-3 grid gap-1 text-xs text-muted-foreground">
        {costNotes(cost, live).map((note) => (
          <p key={note}>{note}</p>
        ))}
      </div>
    </>
  );
}

// The estimated cost of one job as a chart, by run, by role and by token type.
export function JobCostDialog({ project, jobId, live, onClose }: Props) {
  const query = useJobCost(project, jobId);
  const cost = query.data;
  return (
    <Dialog
      open
      onOpenChange={(open) => !open && onClose()}
      title={`Job ${jobId} cost`}
      // Anchored at the top, so the tabs stay put when a shorter chart shrinks the dialog. A tab
      // that moves under the mouse turns its click into a backdrop click, which closes the dialog.
      className="mt-[6vh] max-h-[88vh] max-w-4xl overflow-y-auto"
    >
      {query.isPending ? <p className="mt-3 text-muted-foreground">Loading the cost...</p> : null}
      {query.isError ? (
        <div className="mt-3 grid gap-2">
          <p className="text-muted-foreground">{query.error.message}</p>
          <div>
            <Button size="sm" variant="outline" onClick={() => void query.refetch()}>
              Try again
            </Button>
          </div>
        </div>
      ) : null}
      {cost && cost.runs.length === 0 ? (
        <p className="mt-3 text-muted-foreground">No agent runs recorded for this job yet.</p>
      ) : null}
      {cost && cost.runs.length > 0 ? <Body cost={cost} live={live} /> : null}
    </Dialog>
  );
}
