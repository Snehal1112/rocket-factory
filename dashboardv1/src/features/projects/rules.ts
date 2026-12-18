import type { Project } from "@/api/types";

export const PROJECT_KEY = "factory-project";

export function byName(list: Project[]): Project[] {
  return [...list].sort((a, b) => a.name.localeCompare(b.name));
}

// Keeps the current choice while it still exists, else the first project that can take work.
export function selectProject(list: Project[], current: string | null): string | null {
  const items = byName(list);
  if (items.length === 0) return null;
  if (current && items.some((project) => project.name === current)) return current;
  return (items.find((project) => project.status !== "disabled") ?? items[0]).name;
}
