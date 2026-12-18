import { CopyChip } from "./CopyChip";

const COMMANDS = [
  { command: "/factory <feature>", description: "Start a job and write its plan" },
  { command: "factory run", description: "Let the driver move jobs through their stages" },
  { command: "factory approve <job-id>", description: "Release a job that is waiting for you" },
  {
    command: "factory rework <job-id> <note>",
    description: "Send a job back to the builder with a note",
  },
  { command: "factory cancel <job-id>", description: "Stop a job and clean it up" },
  { command: "factory status", description: "List every job in the terminal" },
];

export function CommandsPanel() {
  return (
    <section className="mt-6 rounded-lg border bg-card p-4">
      <h2 className="mb-2 text-sm font-semibold">Commands</h2>
      <dl className="grid grid-cols-[auto_1fr] items-center gap-x-4 gap-y-2">
        {COMMANDS.map(({ command, description }) => (
          <div key={command} className="contents">
            <dt>
              <CopyChip command={command} />
            </dt>
            <dd className="text-muted-foreground">{description}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
