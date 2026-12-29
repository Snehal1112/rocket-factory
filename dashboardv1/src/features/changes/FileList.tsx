import { type KeyboardEvent, useEffect, useId } from "react";
import type { ChangedFile } from "@/api/types";
import { thousands } from "@/lib/format";
import { baseName, folderOf } from "@/lib/patch";
import { cn } from "@/lib/utils";

type Props = {
  // The files in display order.
  files: ChangedFile[];
  selected: number;
  onSelect: (index: number) => void;
};

const MODIFIED = { mark: "M", className: "text-muted-foreground" };
const STATUS: Record<string, { mark: string; className: string }> = {
  added: { mark: "A", className: "text-success" },
  deleted: { mark: "D", className: "text-destructive" },
  renamed: { mark: "R", className: "text-attention" },
};

type Group = { folder: string; rows: { file: ChangedFile; index: number }[] };

// Neighbouring files of one folder share a group. The files are already in folder order.
function groupByFolder(files: ChangedFile[]): Group[] {
  const groups: Group[] = [];
  files.forEach((file, index) => {
    const folder = folderOf(file.path);
    const last = groups.at(-1);
    if (last && last.folder === folder) last.rows.push({ file, index });
    else groups.push({ folder, rows: [{ file, index }] });
  });
  return groups;
}

// The files of a job as a listbox. Up and down arrows move the selection.
export function FileList({ files, selected, onSelect }: Props) {
  const prefix = useId();
  const optionId = (index: number) => `${prefix}-${index}`;
  const widest = Math.max(1, ...files.map((file) => file.added + file.removed));

  // The id is rebuilt from the prefix inside the effect, so it runs only when the selection moves.
  useEffect(() => {
    document.getElementById(`${prefix}-${selected}`)?.scrollIntoView?.({ block: "nearest" });
  }, [selected, prefix]);

  const move = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const next = selected + (event.key === "ArrowDown" ? 1 : -1);
    onSelect(Math.min(files.length - 1, Math.max(0, next)));
  };

  return (
    <div
      role="listbox"
      aria-label="Changed files"
      aria-activedescendant={optionId(selected)}
      tabIndex={0}
      onKeyDown={move}
      className="outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:ring-inset"
    >
      {groupByFolder(files).map((group) => (
        // A fieldset is not allowed inside a listbox, so the folder is a group by role.
        // biome-ignore lint/a11y/useSemanticElements: see above.
        <div key={group.folder} role="group" aria-label={group.folder || "Top folder"}>
          <p aria-hidden="true" className="truncate px-3 pt-2 text-muted-foreground text-xs">
            {group.folder || "/"}
          </p>
          {group.rows.map(({ file, index }) => {
            const status = STATUS[file.status] ?? MODIFIED;
            return (
              // The listbox takes the arrow keys, so an option needs no key handler of its own.
              // biome-ignore lint/a11y/useKeyWithClickEvents: the listbox handles the keys.
              <div
                key={file.path}
                id={optionId(index)}
                role="option"
                aria-selected={index === selected}
                tabIndex={-1}
                onClick={() => onSelect(index)}
                className={cn(
                  "grid cursor-pointer grid-cols-[1rem_1fr_auto] items-center gap-2 px-3 py-1 hover:bg-accent",
                  index === selected && "bg-primary-wash",
                )}
              >
                <span title={file.status} className={cn("font-semibold", status.className)}>
                  {status.mark}
                </span>
                <span className="truncate">{baseName(file.path)}</span>
                <span className="flex items-center gap-2 tabular-nums">
                  <span className="text-success">
                    {file.binary ? "bin" : `+${thousands(file.added)}`}
                  </span>
                  {file.removed > 0 ? (
                    <span className="text-destructive">−{thousands(file.removed)}</span>
                  ) : null}
                  <span aria-hidden="true" className="h-2 w-12 rounded-sm bg-muted">
                    <span
                      className="block h-full rounded-sm bg-primary"
                      style={{ width: `${((file.added + file.removed) / widest) * 100}%` }}
                    />
                  </span>
                </span>
              </div>
            );
          })}
        </div>
      ))}
    </div>
  );
}
