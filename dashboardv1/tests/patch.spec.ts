import { describe, expect, it } from "vitest";
import { parsePatch } from "@/lib/patch";

describe("parsePatch", () => {
  it("numbers_both_sides_from_the_hunk_header", () => {
    const lines = parsePatch("@@ -4,2 +4,2 @@ fn a() {\n same\n-old\n+new\n");
    expect(lines.map((l) => [l.kind, l.old, l.new, l.text])).toEqual([
      ["hunk", null, null, "@@ -4,2 +4,2 @@ fn a() {"],
      ["same", 4, 4, "same"],
      ["del", 5, null, "old"],
      ["add", null, 5, "new"],
    ]);
  });

  it("an_empty_patch_has_no_lines", () => {
    expect(parsePatch("")).toEqual([]);
  });

  it("a_no_newline_marker_is_not_a_line", () => {
    const lines = parsePatch("@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+b\n");
    expect(lines.map((l) => [l.kind, l.text])).toEqual([
      ["hunk", "@@ -1 +1 @@"],
      ["del", "a"],
      ["add", "b"],
    ]);
  });

  it("a_second_hunk_restarts_the_numbers", () => {
    const lines = parsePatch("@@ -1 +1 @@\n-a\n+b\n@@ -40,2 +41,2 @@\n x\n y\n");
    expect(lines.filter((l) => l.kind === "same").map((l) => [l.old, l.new])).toEqual([
      [40, 41],
      [41, 42],
    ]);
  });
});
