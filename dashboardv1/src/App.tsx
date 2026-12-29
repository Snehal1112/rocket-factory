import { useEffect, useState as useLocalState } from "react";
import { ApiError } from "@/api/client";
import { useBudget, useMode, useProjects, useState, useVersion } from "@/api/hooks";
import type { Job } from "@/api/types";
import { ActionDialog, type ActionRequest } from "@/features/actions/ActionDialog";
import { useDirectAction } from "@/features/actions/useDirectAction";
import { writeErrorText } from "@/features/actions/useWrite";
import { ErrorBanner } from "@/features/banner/ErrorBanner";
import { Board } from "@/features/board/Board";
import { BudgetStrip } from "@/features/budget/BudgetStrip";
import type { CardAction } from "@/features/cards/JobCard";
import { ChangesDrawer } from "@/features/changes/ChangesDrawer";
import { CommandsPanel } from "@/features/commands/CommandsPanel";
import { CostsPanel } from "@/features/costs/CostsPanel";
import { Header } from "@/features/header/Header";
import { JobCostDialog } from "@/features/job-cost/JobCostDialog";
import { NewJobPanel } from "@/features/new-job/NewJobPanel";
import { LogNotice } from "@/features/notice/LogNotice";
import { UnassignedAgents } from "@/features/others/UnassignedAgents";
import { ParkDialog } from "@/features/park/ParkDialog";
import { ProjectNote } from "@/features/projects/ProjectNote";
import { ProjectTabs } from "@/features/projects/ProjectTabs";
import { useSelectedProject } from "@/features/projects/useSelectedProject";
import { canRetry } from "@/lib/actions";
import { type HeaderStatus, headerStatus } from "@/lib/format";
import { Toaster } from "@/ui/toaster";

function errorMessage(error: Error | null): string | null {
  if (!error) return null;
  return error instanceof ApiError ? `${error.code}: ${error.message}` : error.message;
}

export default function App() {
  const mode = useMode();
  const projects = useProjects();
  const projectList = projects.data ?? [];
  const [selected, select] = useSelectedProject(projectList);
  const project = projectList.find((item) => item.name === selected) ?? null;
  // A disabled project is never polled: it has no board to show.
  const disabled = project?.status === "disabled";
  const state = useState(disabled ? null : selected);
  const budget = useBudget();
  const version = useVersion();
  const [dismissed, setDismissed] = useLocalState<string | null>(null);
  const unreachable = mode.isError || state.isError;
  const lastOk = state.dataUpdatedAt ? state.dataUpdatedAt / 1000 : null;
  const status: HeaderStatus = disabled
    ? { level: "warn", text: "Project disabled" }
    : headerStatus(state.data, unreachable, lastOk);

  // In home mode a failed state poll shows its code too. A success clears the error.
  // Retry and a plain approve send at once. The other actions open a dialog first. A failed one
  // shows its code in the banner.
  const direct = useDirectAction();
  const banner =
    (direct.error ? writeErrorText(direct.error) : null) ??
    errorMessage(projects.error) ??
    (mode.data === "home" ? errorMessage(state.error) : null);
  // A dismissal is forgotten once the error is gone, so the same error shows again after a recovery.
  useEffect(() => {
    if (banner === null) setDismissed(null);
  }, [banner]);

  const [request, setRequest] = useLocalState<ActionRequest | null>(null);
  const [parkId, setParkId] = useLocalState<string | null>(null);
  const [costId, setCostId] = useLocalState<string | null>(null);
  const [changesId, setChangesId] = useLocalState<string | null>(null);
  const parkedJob = state.data?.jobs.find((job) => job.id === parkId);
  const costJob = state.data?.jobs.find((job) => job.id === costId);
  const act = (action: CardAction, job: Job) => {
    if (selected === null) return;
    if (action === "retry" || action === "approve") void direct.start(action, job, selected);
    else setRequest({ kind: action, job, project: selected });
  };
  const retryParked = () => {
    if (parkedJob && selected) void direct.start("retry", parkedJob, selected);
  };

  return (
    <div className="w-full px-4 pt-5 pb-8">
      <Header status={status} version={version.data} />
      <BudgetStrip usage={budget.isError ? null : budget.data} />
      <ErrorBanner
        error={banner === dismissed ? null : banner}
        onDismiss={() => setDismissed(banner)}
      />
      <ProjectTabs projects={projectList} selected={selected} onSelect={select} />
      <ProjectNote project={project} />
      {mode.data === "home" ? <NewJobPanel project={project} /> : null}
      {state.data && !disabled ? (
        <Board
          // A new project starts at page 1 of every lane.
          key={selected ?? ""}
          state={state.data}
          project={mode.data === "home" ? selected : null}
          onAction={act}
          onPark={setParkId}
          onCost={setCostId}
          onChanges={setChangesId}
        />
      ) : null}
      {state.data && !disabled ? (
        <>
          <CostsPanel costs={state.data.costs} now={state.data.generated_at} />
          <UnassignedAgents agents={state.data.unassigned_agents} now={state.data.generated_at} />
          <LogNotice state={state.data} />
        </>
      ) : null}
      {request ? (
        <ActionDialog
          request={request}
          onClose={() => setRequest(null)}
          onDone={() => setRequest(null)}
        />
      ) : null}
      {parkId !== null ? (
        <ParkDialog
          project={selected}
          jobId={parkId}
          onClose={() => setParkId(null)}
          onRetry={parkedJob && selected && canRetry(parkedJob) ? retryParked : undefined}
          retryBusy={direct.busy}
          moved={parkedJob?.stage !== "needs-human"}
          fallbackReason={parkedJob?.reason}
        />
      ) : null}
      {costId !== null ? (
        <JobCostDialog
          key={costId}
          project={selected}
          jobId={costId}
          live={costJob?.token_view?.live === true}
          onClose={() => setCostId(null)}
        />
      ) : null}
      {changesId !== null ? (
        <ChangesDrawer
          key={changesId}
          project={selected}
          jobId={changesId}
          onClose={() => setChangesId(null)}
        />
      ) : null}
      <CommandsPanel />
      <Toaster />
    </div>
  );
}
