import type { ChangedFile } from "@/api/types";
import { type PatchLine, parsePatch } from "@/lib/patch";

const ROW: Record<PatchLine["kind"], string> = {
  hunk: "bg-muted text-muted-foreground",
  add: "bg-success-wash",
  del: "bg-destructive-wash",
  same: "",
};

const MARK: Record<PatchLine["kind"], string> = { hunk: "", add: "+", del: "−", same: "" };

const NUMBER = "w-12 select-none px-2 text-right align-top text-muted-foreground";

function Lines({ lines }: { lines: PatchLine[] }) {
  // The text is a React child, so markup in a patch is shown as text and never parsed.
  return (
    <div className="overflow-x-auto">
      <table className="w-max min-w-full border-collapse text-xs">
        <tbody>
          {lines.map((line, index) =>
            line.kind === "hunk" ? (
              // A patch has no line ids and never reorders.
              // biome-ignore lint/suspicious/noArrayIndexKey: the lines are static.
              <tr key={index} className={ROW.hunk}>
                <td colSpan={4} className="px-2 whitespace-pre">
                  {line.text}
                </td>
              </tr>
            ) : (
              // biome-ignore lint/suspicious/noArrayIndexKey: the lines are static.
              <tr key={index} className={ROW[line.kind]}>
                <td className={NUMBER}>{line.old}</td>
                <td className={NUMBER}>{line.new}</td>
                <td className="w-4 select-none text-center align-top">{MARK[line.kind]}</td>
                <td className="pr-3 whitespace-pre">{line.text}</td>
              </tr>
            ),
          )}
        </tbody>
      </table>
    </div>
  );
}

// The diff of one file. A binary file and a patch that was cut get a note instead of the lines.
export function DiffView({ file }: { file: ChangedFile }) {
  const title = file.old_path ? `${file.old_path} → ${file.path}` : file.path;
  return (
    <div className="min-w-0">
      <h3 className="sticky top-0 border-b bg-popover px-3 py-2 font-medium break-all">{title}</h3>
      {file.binary ? <p className="p-3 text-muted-foreground">Binary file, not shown</p> : null}
      {!file.binary ? <Lines lines={parsePatch(file.patch)} /> : null}
      {file.cut ? (
        <p className="border-t p-3 text-attention">This file is too large to show in full</p>
      ) : null}
    </div>
  );
}
