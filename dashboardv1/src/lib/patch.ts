export type PatchLine = {
  kind: "hunk" | "add" | "del" | "same";
  old: number | null;
  new: number | null;
  text: string;
};

type Located = { path: string };

// The folder of a path with its closing slash, empty for a file at the top.
export function folderOf(path: string): string {
  return path.slice(0, path.lastIndexOf("/") + 1);
}

// The file name of a path, without its folder.
export function baseName(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}

// Files by folder and then by name, so the files of one folder sit together.
export function orderFiles<T extends Located>(files: T[]): T[] {
  return [...files].sort((a, b) => {
    const folders = compare(folderOf(a.path), folderOf(b.path));
    return folders !== 0 ? folders : compare(baseName(a.path), baseName(b.path));
  });
}

function compare(a: string, b: string): number {
  if (a === b) return 0;
  return a < b ? -1 : 1;
}

const HUNK = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/;

// Turns the text of a unified patch into numbered lines. Text before the first hunk header and the
// "No newline" markers are left out.
export function parsePatch(patch: string): PatchLine[] {
  const lines: PatchLine[] = [];
  let old = 0;
  let next = 0;
  let inHunk = false;
  for (const raw of patch.split("\n")) {
    const header = HUNK.exec(raw);
    if (header) {
      old = Number(header[1]);
      next = Number(header[2]);
      inHunk = true;
      lines.push({ kind: "hunk", old: null, new: null, text: raw });
    } else if (inHunk && raw.startsWith("+")) {
      lines.push({ kind: "add", old: null, new: next++, text: raw.slice(1) });
    } else if (inHunk && raw.startsWith("-")) {
      lines.push({ kind: "del", old: old++, new: null, text: raw.slice(1) });
    } else if (inHunk && raw.startsWith(" ")) {
      lines.push({ kind: "same", old: old++, new: next++, text: raw.slice(1) });
    }
  }
  return lines;
}
