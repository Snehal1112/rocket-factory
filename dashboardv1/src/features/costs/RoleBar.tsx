import { type RoleSegment, roleBar } from "@/lib/cost";
import { cn } from "@/lib/utils";

const FILL: Record<string, string> = {
  "role-builder": "bg-primary",
  "role-committer": "bg-attention",
  "role-reviewer": "bg-muted-foreground",
  "role-message": "bg-input",
  "role-kb": "bg-untested",
  "role-other": "bg-untested",
};

function fill(segment: RoleSegment): string {
  return cn(segment.className, FILL[segment.className]);
}

// A stacked bar of the role shares and a text legend.
export function RoleBar({ roles }: { roles: Record<string, number> | null | undefined }) {
  const segments = roleBar(roles);
  if (segments.length === 0) return null;
  const label = segments.map(({ role, pct }) => `${role} ${pct}%`).join(", ");
  return (
    <>
      <div
        role="img"
        aria-label={`Share of tokens by role: ${label}`}
        className="flex h-2 overflow-hidden rounded-full bg-muted"
      >
        {segments.map((segment) => (
          <span
            key={segment.role}
            data-role={segment.role}
            className={cn("block h-full border-r border-card", fill(segment))}
            style={{ width: `${segment.pct}%` }}
          />
        ))}
      </div>
      <ul className="mt-2 flex list-none flex-wrap gap-x-4 gap-y-1 p-0 text-xs">
        {segments.map((segment) => (
          <li key={segment.role}>
            <span
              aria-hidden="true"
              className={cn("mr-1.5 inline-block size-[0.6rem] rounded-sm", fill(segment))}
            />
            {segment.role} {segment.pct}%
          </li>
        ))}
      </ul>
    </>
  );
}
