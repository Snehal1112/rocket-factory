import type { Project } from "@/api/types";
import { cn } from "@/lib/utils";
import { Tabs, TabsList, TabsTrigger } from "@/ui/tabs";
import { byName } from "./rules";

// One tab per project, by name. A disabled project shows its reason and a busy one says so.
export function ProjectTabs({
  projects,
  selected,
  onSelect,
}: {
  projects: Project[];
  selected: string | null;
  onSelect: (name: string) => void;
}) {
  if (projects.length === 0) return null;
  return (
    <Tabs value={selected ?? ""} onValueChange={onSelect} className="mt-4">
      <TabsList aria-label="Projects" className="h-auto flex-wrap gap-1.5 bg-transparent p-0">
        {byName(projects).map((project) => {
          const disabled = project.status === "disabled";
          const busy = project.status === "busy";
          return (
            <TabsTrigger
              key={project.name}
              value={project.name}
              title={project.reason ?? undefined}
              className={cn(
                "h-auto flex-none rounded-full border-border bg-card px-3 py-1 text-[13px] font-normal text-foreground hover:border-primary data-[state=active]:border-primary data-[state=active]:bg-primary-wash data-[state=active]:text-primary data-[state=active]:shadow-none",
                disabled && "text-muted-foreground",
              )}
            >
              {project.name}
              {disabled && (
                <span className="text-[11.5px] text-destructive">
                  disabled: {project.reason || "cannot take work"}
                </span>
              )}
              {busy && <span className="text-[11.5px] text-attention">busy</span>}
            </TabsTrigger>
          );
        })}
      </TabsList>
    </Tabs>
  );
}
