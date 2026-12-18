import type { Job } from "@/api/types";
import { type AgentStatus, agentView } from "@/lib/format";
import { cn } from "@/lib/utils";
import { useFold } from "./useFold";

const DOT_CLASS: Record<AgentStatus, string> = {
  running: "animate-pulse bg-primary motion-reduce:animate-none",
  stale: "bg-attention",
  done: "bg-success",
};

export function AgentLine({ agent, now }: { agent: Job["agents"][number]; now: number }) {
  const view = agentView(agent, now);
  return (
    <li data-agent={view.status} className="flex flex-wrap items-center gap-x-2 gap-y-0.5">
      <span
        aria-hidden="true"
        className={cn("size-[7px] flex-none rounded-full", DOT_CLASS[view.status])}
      />
      <span className="font-semibold">{view.kind}</span>
      <span className="text-muted-foreground">{view.status}</span>
      {view.span ? <span className="text-muted-foreground">{view.span}</span> : null}
      {view.count ? <span className="ml-auto text-muted-foreground">{view.count}</span> : null}
      {view.detail ? (
        <span className="basis-full whitespace-pre-wrap pl-4 text-muted-foreground [overflow-wrap:anywhere]">
          {view.detail}
        </span>
      ) : null}
    </li>
  );
}

// The agent activity of a job. The list is open while an agent works, unless the job has merged.
export function Agents({
  agents,
  now,
  merged = false,
}: {
  agents: Job["agents"];
  now: number;
  merged?: boolean;
}) {
  // Any status but done counts as working, as on the old page.
  const live = agents.filter((agent) => agent.status !== "done").length;
  const fold = useFold(live > 0 && !merged);
  if (agents.length === 0) return null;
  const finished = agents.length - live;
  const parts = [live > 0 ? `${live} working` : "", finished > 0 ? `${finished} finished` : ""];
  return (
    <details open={fold.open} onToggle={fold.onToggle} className="mt-2 border-t pt-2 text-xs">
      <summary className="cursor-pointer text-muted-foreground">
        Agent activity{" "}
        <span className="ml-1 text-foreground">{parts.filter(Boolean).join(", ")}</span>
      </summary>
      <ul className="mt-2 grid gap-1.5">
        {agents.map((agent) => (
          <AgentLine key={agent.agent_id} agent={agent} now={now} />
        ))}
      </ul>
    </details>
  );
}
