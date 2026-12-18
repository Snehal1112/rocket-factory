import { useEffect, useState } from "react";
import type { Project } from "@/api/types";
import { PROJECT_KEY, selectProject } from "./rules";

function stored(): string | null {
  try {
    return sessionStorage.getItem(PROJECT_KEY);
  } catch {
    return null;
  }
}

function store(name: string) {
  try {
    sessionStorage.setItem(PROJECT_KEY, name);
  } catch {
    // Storage may be blocked. The choice then lasts until the page reloads.
  }
}

// The selected project: restored from sessionStorage, else the first usable project by name.
export function useSelectedProject(projects: Project[]): [string | null, (name: string) => void] {
  const [choice, setChoice] = useState<string | null>(stored);
  const selected = selectProject(projects, choice);
  useEffect(() => {
    if (selected) store(selected);
  }, [selected]);
  return [selected, setChoice];
}
