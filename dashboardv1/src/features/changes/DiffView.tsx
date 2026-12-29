import { ChevronDownIcon, ChevronRightIcon } from "lucide-react";
import { memo, type Ref, useMemo } from "react";
import type { ChangedFile } from "@/api/types";
import { copyText } from "@/lib/copy";
import { plural, thousands } from "@/lib/format";
import { type PatchLine, parsePatch } from "@/lib/patch";
import { Button } from "@/ui/button";
import { toast } from "@/ui/toaster";

// A file with more changed lines than this starts folded.
const FOLD_LINES = 400;

// The row tint, the sign and the tint of the changed part of each kind of line.
const LINE: Record<"add" | "del" | "same", { row: string; sign: string; strong: string }> = {
  add: { row: "bg-success-wash", sign: "+", strong: "bg-success-strong" },
  del: { row: "bg-destructive-wash", sign: "−", strong: "bg-destructive-strong" },
  same: { row: "", sign: "", strong: "" },
};

const NUMBER = "select-none px-2 text-right align-top text-muted-foreground";

// A deleted file and a very large one start folded.
export function startsFolded(file: ChangedFile): boolean {
  return file.status === "deleted" || file.added + file.removed > FOLD_LINES;
}

// The text of a line, with the changed part in a stronger tint.
function Text({ line }: { line: PatchLine }) {
  if (!line.mark || line.kind === "hunk") return line.text;
  const [start, end] = line.mark;
  return (
    <>
      {line.text.slice(0, start)}
      <span className={LINE[line.kind].strong}>{line.text.slice(start, end)}</span>
      {line.text.slice(end)}
    </>
  );
}

// The quiet line between two hunks. The first hunk of a file, or one that follows on directly, has
// no gap and draws nothing.
function Divider({ line }: { line: PatchLine }) {
  const gap = line.gap ?? 0;
  if (gap === 0) return null;
  const label = `${thousands(gap)} unchanged ${plural(gap, "line", "lines")}`;
  return (
    <tr className="bg-muted text-muted-foreground">
      <td colSpan={4} className="px-2 py-0.5 [overflow-wrap:anywhere]">
        {line.context ? `${label} ${line.context}` : label}
      </td>
    </tr>
  );
}

// Memoized, because the page re-renders every file when scrolling moves the selection.
const Lines = memo(function Lines({ lines }: { lines: PatchLine[] }) {
  // The text is a React child, so markup in a patch is shown as text and never parsed.
  return (
    <table className="w-full table-fixed border-collapse text-xs">
      <colgroup>
        <col className="w-12" />
        <col className="w-12" />
        <col className="w-4" />
        <col />
      </colgroup>
      <tbody>
        {lines.map((line, index) =>
          line.kind === "hunk" ? (
            // A patch has no line ids and never reorders.
            // biome-ignore lint/suspicious/noArrayIndexKey: the lines are static.
            <Divider key={index} line={line} />
          ) : (
            // biome-ignore lint/suspicious/noArrayIndexKey: the lines are static.
            <tr key={index} className={LINE[line.kind].row}>
              <td className={NUMBER}>{line.old}</td>
              <td className={NUMBER}>{line.new}</td>
              <td className="select-none text-center align-top">{LINE[line.kind].sign}</td>
              <td className="pr-3 whitespace-pre-wrap [overflow-wrap:anywhere]">
                <Text line={line} />
              </td>
            </tr>
          ),
        )}
      </tbody>
    </table>
  );
});

// What a file with no lines to draw says, or `null` when it has some.
function emptyNote(file: ChangedFile, lines: PatchLine[]): string | null {
  if (file.binary) return "Binary file, not shown";
  if (lines.length > 0 || file.cut) return null;
  return file.status === "renamed" ? "Renamed, no line changes" : "No line changes";
}

function Body({ file }: { file: ChangedFile }) {
  const { binary, patch } = file;
  const lines = useMemo(() => (binary ? [] : parsePatch(patch)), [binary, patch]);
  const note = emptyNote(file, lines);
  return (
    <>
      {note ? <p className="p-3 text-muted-foreground">{note}</p> : null}
      {lines.length > 0 ? <Lines lines={lines} /> : null}
      {file.cut ? (
        <p className="border-t p-3 text-attention">This file is too large to show in full</p>
      ) : null}
    </>
  );
}

type Props = {
  file: ChangedFile;
  folded: boolean;
  onToggle: () => void;
  // The section element, so the page can scroll to it and watch it.
  ref?: Ref<HTMLElement>;
};

// One file of the review page: a header that stays at the top of the column while the file is in
// view, and the diff below it. A folded file shows the header only.
export function DiffView({ file, folded, onToggle, ref }: Props) {
  const title = file.old_path ? `${file.old_path} → ${file.path}` : file.path;
  const changed = file.added + file.removed;
  const copyPath = async () => {
    toast(
      (await copyText(file.path)) ? `Copied ${file.path}` : "Copy failed. Select the path by hand.",
    );
  };
  return (
    <section
      ref={ref}
      className="min-w-0 [contain-intrinsic-size:auto_24rem] [content-visibility:auto]"
    >
      <header className="sticky top-0 z-10 flex items-center gap-2 border-b bg-popover px-3 py-1.5">
        <Button
          size="icon-xs"
          variant="ghost"
          aria-label={`${folded ? "Show" : "Hide"} ${file.path}`}
          aria-expanded={!folded}
          onClick={onToggle}
        >
          {folded ? (
            <ChevronRightIcon aria-hidden="true" />
          ) : (
            <ChevronDownIcon aria-hidden="true" />
          )}
        </Button>
        <h3 className="min-w-0 flex-1 font-medium break-all">{title}</h3>
        {folded ? (
          <span className="text-muted-foreground tabular-nums">
            {thousands(changed)} {plural(changed, "changed line", "changed lines")}
          </span>
        ) : null}
        <span className="text-success tabular-nums">
          {file.binary ? "bin" : `+${thousands(file.added)}`}
        </span>
        {file.removed > 0 ? (
          <span className="text-destructive tabular-nums">−{thousands(file.removed)}</span>
        ) : null}
        <Button size="xs" variant="outline" onClick={() => void copyPath()}>
          Copy path
        </Button>
      </header>
      {folded ? null : <Body file={file} />}
    </section>
  );
}
