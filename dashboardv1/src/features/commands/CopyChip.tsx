import { copyText } from "@/lib/copy";
import { toast } from "@/ui/toaster";

// A command that copies itself to the clipboard on click and says so in a toast. An empty command
// gets no chip.
export function CopyChip({ command }: { command: string }) {
  if (!command) return null;
  const copy = async () => {
    const ok = await copyText(command);
    toast(ok ? `Copied ${command}` : "Copy failed. Select the command by hand.");
  };
  return (
    <button
      type="button"
      title="Copy to the clipboard"
      onClick={copy}
      className="max-w-full cursor-pointer rounded-[3px] border bg-muted px-1.5 py-px text-left font-mono text-[0.9em] [overflow-wrap:anywhere] hover:border-primary focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary"
    >
      {command}
    </button>
  );
}
