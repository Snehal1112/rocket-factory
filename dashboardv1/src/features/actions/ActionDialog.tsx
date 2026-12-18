import { useId, useState } from "react";
import { postApi } from "@/api/client";
import type { Job } from "@/api/types";
import { dialogBody, dialogView, jobPathFor, openChanges } from "@/lib/actions";
import { Button } from "@/ui/button";
import { Checkbox } from "@/ui/checkbox";
import { Dialog } from "@/ui/dialog";
import { Input } from "@/ui/input";
import { useWrite, writeErrorText } from "./useWrite";

export type DialogKind = "rework" | "cancel" | "waive" | "override";
export type ActionRequest = { kind: DialogKind; job: Job; project: string };

const DONE: Record<DialogKind, (id: string) => string> = {
  rework: (id) => `Sent job ${id} back`,
  cancel: (id) => `Cancelled job ${id}`,
  waive: (id) => `Approved job ${id} with a waiver`,
  override: (id) => `Approved job ${id} over failed checks`,
};

// Waive and override are approves that carry a reason.
function routeOf(kind: DialogKind): string {
  return kind === "waive" || kind === "override" ? "approve" : kind;
}

// The confirm dialog of rework, cancel and an approve with a reason. The commit is read from the
// job given at open, so a board redraw cannot change what is approved.
export function ActionDialog({
  request,
  onClose,
  onDone,
}: {
  request: ActionRequest;
  onClose: () => void;
  onDone: () => void;
}) {
  const { kind, job, project } = request;
  const view = dialogView(kind, job.id, job);
  const write = useWrite();
  const [note, setNote] = useState("");
  const [force, setForce] = useState(false);
  const [problem, setProblem] = useState("");
  const noteId = useId();
  if (!view) return null;

  const submit = async () => {
    const body = dialogBody(kind, { note, force, blockers: openChanges(job), head: job.head });
    if (typeof body.error === "string") {
      setProblem(body.error);
      return;
    }
    const path = jobPathFor(project, job.id, routeOf(kind));
    if (!path) {
      setProblem("The project or job id is not valid.");
      return;
    }
    setProblem("");
    await write.run(async () => {
      await postApi(path, body);
      onDone();
      return DONE[kind](job.id);
    });
  };

  const shown = problem || (write.error ? writeErrorText(write.error) : "");

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()} title={view.title}>
      <div className="mt-3 grid gap-3">
        {view.warning ? (
          <p className="rounded-md border border-attention bg-attention-wash px-2 py-1.5 text-attention [overflow-wrap:anywhere]">
            {view.warning}
          </p>
        ) : null}
        <label htmlFor={noteId} className="grid gap-1 text-xs text-muted-foreground">
          {view.label}
          <Input id={noteId} value={note} onChange={(event) => setNote(event.target.value)} />
        </label>
        {shown ? (
          <p role="alert" className="text-destructive">
            {shown}
          </p>
        ) : null}
        {view.force ? (
          <Checkbox
            label="Force (cancel even with a live job lease)"
            checked={force}
            onChange={(event) => setForce(event.target.checked)}
          />
        ) : null}
        <div className="flex gap-2">
          <Button type="button" disabled={write.busy} onClick={submit}>
            {view.submit}
          </Button>
          <Button type="button" variant="outline" onClick={onClose}>
            Close
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
