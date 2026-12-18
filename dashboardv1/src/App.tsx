import { useEffect, useState as useLocalState } from "react";
import { ApiError } from "@/api/client";
import { useBudget, useMode, useProjects, useState, useVersion } from "@/api/hooks";
import { ErrorBanner } from "@/features/banner/ErrorBanner";
import { BudgetStrip } from "@/features/budget/BudgetStrip";
import { CommandsPanel } from "@/features/commands/CommandsPanel";
import { Header } from "@/features/header/Header";
import { NewJobPanel } from "@/features/new-job/NewJobPanel";
import { ProjectNote } from "@/features/projects/ProjectNote";
import { ProjectTabs } from "@/features/projects/ProjectTabs";
import { useSelectedProject } from "@/features/projects/useSelectedProject";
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
  const banner =
    errorMessage(projects.error) ?? (mode.data === "home" ? errorMessage(state.error) : null);
  // A dismissal is forgotten once the error is gone, so the same error shows again after a recovery.
  useEffect(() => {
    if (banner === null) setDismissed(null);
  }, [banner]);

  return (
    <div className="mx-auto max-w-[1400px] px-4 py-6">
      <Header status={status} version={version.data} />
      <BudgetStrip usage={budget.isError ? null : budget.data} />
      <ErrorBanner
        error={banner === dismissed ? null : banner}
        onDismiss={() => setDismissed(banner)}
      />
      <ProjectTabs projects={projectList} selected={selected} onSelect={select} />
      <ProjectNote project={project} />
      {mode.data === "home" ? <NewJobPanel project={project} /> : null}
      <CommandsPanel />
      <Toaster />
    </div>
  );
}
