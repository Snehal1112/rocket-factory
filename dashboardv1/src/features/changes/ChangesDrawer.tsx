import { useMemo, useState } from "react";
import { useJobChanges } from "@/api/hooks";
import type { Changes } from "@/api/types";
import { plural, thousands } from "@/lib/format";
import { orderFiles } from "@/lib/patch";
import { Button } from "@/ui/button";
import { Drawer, DrawerClose, DrawerDescription, DrawerHeader, DrawerTitle } from "@/ui/drawer";
import { DiffView } from "./DiffView";
import { FileList } from "./FileList";

type Props = {
  project: string | null;
  jobId: string;
  onClose: () => void;
};

function sourceLabel(changes: Changes): string {
  if (changes.source === "branch") return "Not merged yet";
  return changes.commit ? `Merged ${changes.commit}` : "Merged";
}

// The file count, the totals and where the changes come from.
function Summary({ changes }: { changes: Changes }) {
  const total = changes.files.length + changes.omitted;
  const added = changes.files.reduce((sum, file) => sum + file.added, 0);
  const removed = changes.files.reduce((sum, file) => sum + file.removed, 0);
  return (
    <DrawerDescription className="mt-1 flex flex-wrap gap-x-4 tabular-nums">
      {total > 0 ? (
        <>
          <span>
            {thousands(total)} {plural(total, "file", "files")}
          </span>
          <span>{`+${thousands(added)} −${thousands(removed)}`}</span>
        </>
      ) : null}
      <span>{sourceLabel(changes)}</span>
    </DrawerDescription>
  );
}

function Body({ changes }: { changes: Changes }) {
  const files = useMemo(() => orderFiles(changes.files), [changes.files]);
  const [selected, setSelected] = useState(0);
  const file = files[Math.min(selected, files.length - 1)];
  if (!file) {
    return (
      <p className="p-4 text-muted-foreground">
        {changes.source === "already-there"
          ? "This job's files were already on the base branch"
          : "This job changed no files"}
      </p>
    );
  }
  return (
    <div className="grid min-h-0 flex-1 grid-rows-[minmax(0,35%)_minmax(0,1fr)] sm:grid-cols-[minmax(16rem,24rem)_minmax(0,1fr)] sm:grid-rows-1">
      <div className="min-h-0 overflow-y-auto border-b sm:border-r sm:border-b-0">
        <FileList files={files} selected={selected} onSelect={setSelected} />
        {changes.omitted > 0 ? (
          <p className="p-3 text-muted-foreground">
            {thousands(changes.omitted)} more {plural(changes.omitted, "file", "files")}{" "}
            {plural(changes.omitted, "is", "are")} not listed
          </p>
        ) : null}
      </div>
      <div className="min-h-0 overflow-auto">
        <DiffView key={file.path} file={file} />
      </div>
    </div>
  );
}

// The changes of one job in a side panel: its files and the diff of the selected file.
export function ChangesDrawer({ project, jobId, onClose }: Props) {
  const query = useJobChanges(project, jobId);
  const changes = query.data;
  const title = `Job ${jobId} changes`;
  return (
    <Drawer open onOpenChange={(open) => !open && onClose()} title={title}>
      <div className="flex h-full min-h-0 flex-col">
        <DrawerHeader className="border-b px-4 py-3">
          <div>
            <DrawerTitle>{title}</DrawerTitle>
            {changes ? <Summary changes={changes} /> : null}
          </div>
          <DrawerClose onClose={onClose} />
        </DrawerHeader>
        {query.isPending ? (
          <p className="p-4 text-muted-foreground">Loading the changes...</p>
        ) : null}
        {query.isError ? (
          <div className="grid gap-2 p-4">
            <p className="text-muted-foreground">{query.error.message}</p>
            <div>
              <Button size="sm" variant="outline" onClick={() => void query.refetch()}>
                Try again
              </Button>
            </div>
          </div>
        ) : null}
        {changes ? <Body changes={changes} /> : null}
      </div>
    </Drawer>
  );
}
