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
      className="cursor-pointer rounded-md border bg-muted px-2 py-0.5 font-mono text-xs hover:bg-accent"
    >
      {command}
    </button>
  );
}
