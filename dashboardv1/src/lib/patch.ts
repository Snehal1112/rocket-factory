export type PatchLine = {
  kind: "hunk" | "add" | "del" | "same";
  old: number | null;
  new: number | null;
  text: string;
  // Hunk lines: the unchanged lines of the new file before this hunk, 0 for none.
  gap?: number;
  // Hunk lines: the trimmed text after the second `@@`.
  context?: string;
  // Add and del lines: the start and end index of the changed part of `text`.
  mark?: [number, number];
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

const HUNK = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*)$/;

// Words, runs of spaces and single punctuation marks.
const PIECES = /\s+|\w+|[^\s\w]/g;

// A line over this many characters gets no changed-word tint.
const MARK_LIMIT = 500;

// The start and end index in the line of the pieces between the first `head` and the last `tail`
// ones, or `undefined` when none are left.
function span(pieces: string[], head: number, tail: number): [number, number] | undefined {
  const start = pieces.slice(0, head).join("").length;
  const end = pieces.slice(0, pieces.length - tail).join("").length;
  return end > start ? [start, end] : undefined;
}

// Marks the changed part of a removed and an added line that stand for each other.
function markPair(del: PatchLine, add: PatchLine): void {
  if (del.text.length > MARK_LIMIT || add.text.length > MARK_LIMIT) return;
  const a = del.text.match(PIECES) ?? [];
  const b = add.text.match(PIECES) ?? [];
  let head = 0;
  while (head < a.length && head < b.length && a[head] === b[head]) head++;
  let tail = 0;
  while (
    tail < a.length - head &&
    tail < b.length - head &&
    a[a.length - 1 - tail] === b[b.length - 1 - tail]
  ) {
    tail++;
  }
  const shared = [...a.slice(0, head), ...a.slice(a.length - tail)];
  if (!shared.some((piece) => piece.trim() !== "")) return;
  del.mark = span(a, head, tail);
  add.mark = span(b, head, tail);
}

// Pairs each run of removed lines with the run of added lines right after it when both have the
// same length, line by line.
function markWords(lines: PatchLine[]): void {
  let i = 0;
  while (i < lines.length) {
    let end = i;
    while (lines[end]?.kind === "del") end++;
    const dels = end - i;
    let stop = end;
    while (lines[stop]?.kind === "add") stop++;
    if (dels > 0 && stop - end === dels) {
      const adds = lines.slice(end, stop);
      lines.slice(i, end).forEach((del, k) => {
        const add = adds[k];
        if (add) markPair(del, add);
      });
    }
    i = Math.max(stop, i + 1);
  }
}

// Turns the text of a unified patch into numbered lines. Text before the first hunk header and the
// "No newline" markers are left out. A hunk line carries the unchanged lines of the new file before
// it and the text after its second `@@`. Paired changed lines carry the part that changed.
export function parsePatch(patch: string): PatchLine[] {
  const lines: PatchLine[] = [];
  let old = 0;
  let next = 1;
  let inHunk = false;
  for (const raw of patch.split("\n")) {
    const header = HUNK.exec(raw);
    if (header) {
      const start = Number(header[2]);
      lines.push({
        kind: "hunk",
        old: null,
        new: null,
        text: raw,
        gap: Math.max(0, start - next),
        context: (header[3] ?? "").trim(),
      });
      old = Number(header[1]);
      next = start;
      inHunk = true;
    } else if (inHunk && raw.startsWith("+")) {
      lines.push({ kind: "add", old: null, new: next++, text: raw.slice(1) });
    } else if (inHunk && raw.startsWith("-")) {
      lines.push({ kind: "del", old: old++, new: null, text: raw.slice(1) });
    } else if (inHunk && raw.startsWith(" ")) {
      lines.push({ kind: "same", old: old++, new: next++, text: raw.slice(1) });
    }
  }
  markWords(lines);
  return lines;
}
