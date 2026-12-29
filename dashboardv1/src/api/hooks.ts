import { useQuery } from "@tanstack/react-query";
import {
  detectMode,
  fetchBudget,
  fetchChanges,
  fetchJobCost,
  fetchPark,
  fetchProjects,
  fetchState,
  fetchVersion,
} from "./client";

export const STATE_POLL_MS = 1000;
export const VERSION_POLL_MS = 60000;

// Detection asks again every second until it succeeds, so a factoryd that starts later is found.
export function useMode() {
  return useQuery({
    queryKey: ["mode"],
    queryFn: detectMode,
    staleTime: Number.POSITIVE_INFINITY,
    retry: false,
    refetchInterval: (query) => (query.state.data === undefined ? STATE_POLL_MS : false),
  });
}

// Every query key below holds the mode and the project name, so a reply that arrives after a tab
// switch lands under the old key and is never shown for the new project.

export function useProjects() {
  const mode = useMode().data;
  return useQuery({
    queryKey: ["projects"],
    queryFn: fetchProjects,
    enabled: mode === "home",
    refetchInterval: STATE_POLL_MS,
  });
}

export function useState(project: string | null) {
  const mode = useMode().data;
  return useQuery({
    queryKey: ["state", mode, project],
    queryFn: () => fetchState(mode ?? "root", project),
    enabled: mode === "root" || (mode === "home" && project !== null),
    refetchInterval: STATE_POLL_MS,
    retry: false,
  });
}

// The budget is global: it never depends on the selected project.
export function useBudget() {
  const mode = useMode().data;
  return useQuery({
    queryKey: ["budget"],
    queryFn: fetchBudget,
    enabled: mode === "home",
    refetchInterval: STATE_POLL_MS,
    retry: false,
  });
}

export function useVersion() {
  return useQuery({
    queryKey: ["version"],
    queryFn: fetchVersion,
    refetchInterval: VERSION_POLL_MS,
    retry: false,
  });
}

export function usePark(project: string | null, id: string | null) {
  const mode = useMode().data;
  return useQuery({
    queryKey: ["park", mode, project, id],
    queryFn: () => fetchPark(mode ?? "root", project, id ?? ""),
    enabled: mode !== undefined && id !== null && (mode === "root" || project !== null),
    retry: false,
  });
}

// The changes are read again every time the panel opens, because a job that is not merged moves on.
export function useJobChanges(project: string | null, id: string) {
  const mode = useMode().data;
  return useQuery({
    queryKey: ["job-changes", mode, project, id],
    queryFn: () => fetchChanges(mode ?? "root", project, id),
    enabled: mode !== undefined && (mode === "root" || project !== null),
    retry: false,
    staleTime: 0,
  });
}

// The cost is read again every time the dialog opens, because a running agent adds to it.
export function useJobCost(project: string | null, id: string) {
  const mode = useMode().data;
  return useQuery({
    queryKey: ["job-cost", mode, project, id],
    queryFn: () => fetchJobCost(mode ?? "root", project, id),
    enabled: mode !== undefined && (mode === "root" || project !== null),
    retry: false,
    staleTime: 0,
  });
}
