import { useEffect, useRef } from "react";
import { usePark } from "@/api/hooks";
import type { ParkView } from "@/api/types";
import { CopyChip } from "@/features/commands/CopyChip";
import { formatAge } from "@/lib/format";
import { markLines, parkKindClass, parkKindLabel } from "@/lib/park";
import { cn } from "@/lib/utils";
import { Button } from "@/ui/button";
import { Dialog } from "@/ui/dialog";

type Props = {
  project: string | null;
  jobId: string;
  onClose: () => void;
  // Set when the job can retry. The dialog then offers a "Try again" button that calls it.
  onRetry?: () => void;
  // True while the retry runs, so the button cannot send a second one.
  retryBusy?: boolean;
  // True when the job moved on while the dialog was open.
  moved?: boolean;
  // The reason on the card, used as the title when the details carry none.
  fallbackReason?: string | null;
};

const CHIP = {
  "chip-changes": "bg-destructive-wash text-destructive",
  "chip-warn": "bg-attention-wash text-attention",
};

// Park text is rendered as React text nodes, one block per line. It is never HTML.
function Part({ part }: { part: ParkView["parts"][number] }) {
  const lines = markLines(part.text);
  return (
    <section className="[&+&]:mt-4">
      <h3 className="mb-1.5 text-xs font-semibold">
        {part.title} <span className="ml-1 font-normal text-muted-foreground">{part.source}</span>
      </h3>
      {part.truncated ? (
        <p className="mb-1.5 text-xs text-attention">
          The start of this text was cut. Only the last part is shown.
        </p>
      ) : null}
      {/* biome-ignore lint/a11y/useAriaPropsSupportedByRole: the label names the log for screen readers. */}
      <pre
        // A long log must scroll from the keyboard.
        // biome-ignore lint/a11y/noNoninteractiveTabindex: see above.
        tabIndex={0}
        aria-label={part.title}
        className="max-h-88 overflow-auto rounded-md border bg-muted py-2 font-mono text-xs leading-relaxed"
      >
        {lines.map((line, index) => (
          <span
            // Lines have no id and never reorder.
            // biome-ignore lint/suspicious/noArrayIndexKey: the list is static.
            key={index}
            className={cn("block px-3", line.hit && "bg-destructive-wash text-destructive")}
            data-hit={line.hit ? "" : undefined}
          >
            {line.text === "" ? "\u00a0" : line.text}
          </span>
        ))}
      </pre>
    </section>
  );
}

function Body({
  view,
  moved,
  onRetry,
  retryBusy,
}: {
  view: ParkView;
  moved: boolean;
  onRetry?: () => void;
  retryBusy: boolean;
}) {
  const now = Date.now() / 1000;
  const bodyRef = useRef<HTMLDivElement>(null);
  // The first line that matters is scrolled into view once per loaded view, never on a re-render.
  // biome-ignore lint/correctness/useExhaustiveDependencies: the view is the trigger.
  useEffect(() => {
    bodyRef.current?.querySelector("[data-hit]")?.scrollIntoView?.({ block: "center" });
  }, [view]);
  return (
    <>
      <div className="mt-2 flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
        <span className={cn("rounded-full px-2 py-0.5", CHIP[parkKindClass(view.kind)])}>
          {parkKindLabel(view.kind)}
        </span>
        {view.at > 0 ? <time>parked {formatAge(Math.max(0, now - view.at))} ago</time> : null}
      </div>
      {moved ? (
        <p role="status" className="mt-3 rounded-md bg-attention-wash px-2 py-1.5 text-attention">
          This job is no longer waiting for you. The details below are from when it parked.
        </p>
      ) : null}
      <div ref={bodyRef} className="mt-3 max-h-[60vh] overflow-auto">
        {view.parts.length > 0 ? (
          view.parts.map((part, index) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: two parts can share a title and source.
            <Part key={`${index}/${part.title}/${part.source}`} part={part} />
          ))
        ) : (
          <p className="text-muted-foreground">No evidence was recorded for this park.</p>
        )}
      </div>
      {view.next.length > 0 || onRetry ? (
        <footer className="mt-3 border-t pt-3">
          <p className="mb-1.5 text-xs text-muted-foreground">What to do next</p>
          <div className="flex flex-wrap items-center gap-2">
            {onRetry ? (
              <Button size="sm" onClick={onRetry} disabled={retryBusy}>
                Try again
              </Button>
            ) : null}
            {view.next.map((command) => (
              <CopyChip key={command} command={command} />
            ))}
          </div>
        </footer>
      ) : null}
    </>
  );
}

// The "what went wrong" popup of a parked job.
export function ParkDialog({
  project,
  jobId,
  onClose,
  onRetry,
  retryBusy,
  moved,
  fallbackReason,
}: Props) {
  const park = usePark(project, jobId);
  const view = park.data;
  const title = view ? view.reason || fallbackReason || "Needs a human" : "What went wrong";

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()} title={title} className="max-w-3xl">
      <p className="mt-1 text-xs text-muted-foreground">Job {jobId}</p>
      {park.isPending ? <p className="mt-3 text-muted-foreground">Loading the details.</p> : null}
      {park.isError ? (
        <div className="mt-3 grid gap-2">
          <p className="text-muted-foreground">
            The details could not be loaded ({park.error.message}). Check that the server is
            running, then try again.
          </p>
          <div>
            <Button size="sm" variant="outline" onClick={() => void park.refetch()}>
              Reload details
            </Button>
          </div>
        </div>
      ) : null}
      {park.isSuccess && view === null ? (
        <p className="mt-3 text-muted-foreground">No details were recorded for this job.</p>
      ) : null}
      {view ? (
        <Body view={view} moved={moved === true} onRetry={onRetry} retryBusy={retryBusy === true} />
      ) : null}
    </Dialog>
  );
}
