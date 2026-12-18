import type { StateView } from "@/api/types";
import { AgentLine } from "@/features/cards/parts/Agents";

// Agents that run without a job. Nothing shows when there are none.
export function UnassignedAgents({
  agents,
  now,
}: {
  agents: StateView["unassigned_agents"];
  now: number;
}) {
  if (agents.length === 0) return null;
  return (
    <section className="mt-4 rounded-lg border bg-card p-3.5 text-xs">
      <h2 className="mb-2.5 text-[11.5px] font-medium text-muted-foreground">
        Agents without a job
      </h2>
      <ul className="grid gap-1.5">
        {agents.map((agent) => (
          <AgentLine key={agent.agent_id} agent={agent} now={now} />
        ))}
      </ul>
    </section>
  );
}
