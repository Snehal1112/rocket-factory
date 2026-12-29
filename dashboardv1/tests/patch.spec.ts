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

  it("a_hunk_knows_its_unchanged_lines", () => {
    const lines = parsePatch("@@ -5 +5 @@ fn a() {\n-a\n+b\n@@ -40,2 +40,2 @@\n x\n y\n");
    const hunks = lines.filter((l) => l.kind === "hunk");
    expect(hunks.map((l) => [l.gap, l.context])).toEqual([
      [4, "fn a() {"],
      [34, ""],
    ]);
    for (const patch of ["@@ -0,0 +1,2 @@\n+a\n+b\n", "@@ -1 +1 @@\n-a\n+b\n"]) {
      expect(parsePatch(patch)[0]?.gap).toBe(0);
    }
  });

  it("the_changed_words_of_a_pair_are_marked", () => {
    const lines = parsePatch("@@ -1 +1 @@\n-let total = count(a);\n+let total = sum(a);\n");
    const [del, add] = lines.filter((l) => l.kind !== "hunk");
    expect(del?.text.slice(...(del.mark ?? [0, 0]))).toBe("count");
    expect(add?.text.slice(...(add.mark ?? [0, 0]))).toBe("sum");
  });

  it("uneven_runs_have_no_word_marks", () => {
    const lines = parsePatch("@@ -1 +1 @@\n-a x\n+a y\n+a z\n");
    expect(lines.every((l) => l.mark === undefined)).toBe(true);
  });

  it("runs_apart_are_not_paired", () => {
    const lines = parsePatch("@@ -1,2 +1,2 @@\n-v = 1\n keep\n+v = 2\n");
    expect(lines.every((l) => l.mark === undefined)).toBe(true);
  });

  it("an_indent_change_marks_only_the_indent", () => {
    const lines = parsePatch("@@ -1 +1 @@\n-  go();\n+    go();\n");
    const [del, add] = lines.filter((l) => l.kind !== "hunk");
    expect(del?.text.slice(...(del.mark ?? [0, 0]))).toBe("  ");
    expect(add?.text.slice(...(add.mark ?? [0, 0]))).toBe("    ");
  });

  it("lines_with_nothing_in_common_have_no_marks", () => {
    const lines = parsePatch("@@ -1 +1 @@\n-alpha\n+beta\n");
    expect(lines.every((l) => l.mark === undefined)).toBe(true);
  });

  it("a_very_long_pair_has_no_marks", () => {
    const long = "a ".repeat(250);
    const lines = parsePatch(`@@ -1 +1 @@\n-${long}x\n+${long}y\n`);
    expect(lines.every((l) => l.mark === undefined)).toBe(true);
  });

  it("a_second_hunk_restarts_the_numbers", () => {
    const lines = parsePatch("@@ -1 +1 @@\n-a\n+b\n@@ -40,2 +41,2 @@\n x\n y\n");
    expect(lines.filter((l) => l.kind === "same").map((l) => [l.old, l.new])).toEqual([
      [40, 41],
      [41, 42],
    ]);
  });
});
