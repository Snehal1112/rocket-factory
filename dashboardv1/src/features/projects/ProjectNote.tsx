import type { Project } from "@/api/types";

// Says why a disabled project cannot take work. Nothing for any other project.
export function ProjectNote({ project }: { project: Project | null }) {
  if (project?.status !== "disabled") return null;
  return (
    <p className="mt-3 text-attention">
      {project.name} cannot take work: {project.reason || "no reason given"}
    </p>
  );
}
