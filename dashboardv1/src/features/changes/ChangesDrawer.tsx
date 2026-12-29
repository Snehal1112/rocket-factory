import { useEffect, useMemo, useRef, useState } from "react";
import { useJobChanges } from "@/api/hooks";
import type { ChangedFile, Changes } from "@/api/types";
import { plural, thousands } from "@/lib/format";
import { orderFiles } from "@/lib/patch";
import { Button } from "@/ui/button";
import { Drawer, DrawerClose, DrawerDescription, DrawerHeader, DrawerTitle } from "@/ui/drawer";
import { CommitMessage } from "./CommitMessage";
import { DiffView, startsFolded } from "./DiffView";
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

// A job with no files: its message, if there is one, and the reason there is nothing to list.
function NoFiles({ changes }: { changes: Changes }) {
  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <CommitMessage messages={changes.messages} source={changes.source} />
      <p className="p-4 text-muted-foreground">
        {changes.source === "already-there"
          ? "This job's files were already on the base branch"
          : "This job changed no files"}
      </p>
    </div>
  );
}

// The list of files beside one scrolling column: the message first, then every file with its diff.
function Review({ changes, files }: { changes: Changes; files: ChangedFile[] }) {
  const [selected, setSelected] = useState(0);
  // The folds the user changed, by path. A file not in here starts folded or open by its size.
  const [folds, setFolds] = useState<Record<string, boolean>>({});
  const [jump, setJump] = useState<{ index: number } | null>(null);
  const column = useRef<HTMLDivElement>(null);
  const sections = useRef<(HTMLElement | null)[]>([]);

  // A chosen file is unfolded and scrolled to the top of the column.
  const choose = (index: number) => {
    const file = files[index];
    if (!file) return;
    setSelected(index);
    setFolds((prev) => ({ ...prev, [file.path]: false }));
    setJump({ index });
  };

  const toggle = (file: ChangedFile) =>
    setFolds((prev) => ({ ...prev, [file.path]: !(prev[file.path] ?? startsFolded(file)) }));

  // The scroll waits for the render, so the file is unfolded before it moves.
  useEffect(() => {
    if (jump) sections.current[jump.index]?.scrollIntoView?.({ block: "start" });
  }, [jump]);

  // Scrolling marks the file at the top of the column. Without the observer the mark follows only
  // clicks and keys. The files can change while the panel is open, so the watch is set up again
  // for the new sections.
  // biome-ignore lint/correctness/useExhaustiveDependencies: the files decide which sections exist.
  useEffect(() => {
    if (typeof IntersectionObserver === "undefined") return;
    const indexes = new Map<Element, number>();
    sections.current.forEach((section, index) => {
      if (section) indexes.set(section, index);
    });
    const visible = new Set<number>();
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          const index = indexes.get(entry.target);
          if (index === undefined) continue;
          if (entry.isIntersecting) visible.add(index);
          else visible.delete(index);
        }
        if (visible.size > 0) setSelected(Math.min(...visible));
      },
      // Only the top tenth of the column counts, so the topmost file there is the selected one.
      { root: column.current, rootMargin: "0px 0px -90% 0px" },
    );
    for (const section of indexes.keys()) observer.observe(section);
    return () => observer.disconnect();
  }, [files]);

  return (
    <div className="grid min-h-0 flex-1 grid-rows-[minmax(0,35%)_minmax(0,1fr)] sm:grid-cols-[minmax(16rem,24rem)_minmax(0,1fr)] sm:grid-rows-1">
      <div className="min-h-0 overflow-y-auto border-b sm:border-r sm:border-b-0">
        <FileList files={files} selected={selected} onSelect={choose} />
        {changes.omitted > 0 ? (
          <p className="p-3 text-muted-foreground">
            {thousands(changes.omitted)} more {plural(changes.omitted, "file", "files")}{" "}
            {plural(changes.omitted, "is", "are")} not listed
          </p>
        ) : null}
      </div>
      <div ref={column} className="min-h-0 min-w-0 overflow-y-auto">
        <CommitMessage messages={changes.messages} source={changes.source} />
        {files.map((file, index) => (
          <DiffView
            key={file.path}
            ref={(section) => {
              sections.current[index] = section;
            }}
            file={file}
            folded={folds[file.path] ?? startsFolded(file)}
            onToggle={() => toggle(file)}
          />
        ))}
      </div>
    </div>
  );
}

function Body({ changes }: { changes: Changes }) {
  const files = useMemo(() => orderFiles(changes.files), [changes.files]);
  return files.length === 0 ? (
    <NoFiles changes={changes} />
  ) : (
    <Review changes={changes} files={files} />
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
        {changes ? <Body key={jobId} changes={changes} /> : null}
      </div>
    </Drawer>
  );
}
