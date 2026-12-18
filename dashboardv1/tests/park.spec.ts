import { describe, expect, it } from "vitest";
import { markLines, parkKindClass, parkKindLabel } from "@/lib/park";

describe("park helpers", () => {
  it("parkKindLabel and parkKindClass cover every kind", () => {
    const red = ["checks-failed", "changes-remain", "builder-stopped", "builder-blocked"];
    const amber = ["risky-diff", "diff-too-large", "budget-stopped", "nothing-changed", "other"];
    for (const kind of red) expect(parkKindClass(kind), kind).toBe("chip-changes");
    for (const kind of amber) expect(parkKindClass(kind), kind).toBe("chip-warn");
    expect(parkKindClass("something-new")).toBe("chip-warn");
    expect(parkKindLabel("checks-failed")).toBe("Checks failed");
    expect(parkKindLabel("builder-tampered")).toBe("Builder changed a job file");
    expect(parkKindLabel("something-new")).toBe("Needs a human");
  });

  it("markLines marks the lines that matter and keeps the text as is", () => {
    const lines = markLines(
      "error[E0432]: unresolved import\n  --> <b>src/a.rs</b>\ntest a::b ... FAILED\nthread 'x' panicked at src/c.rs:1\n[blocker] src/d.rs wrong\nFAIL cargo check\nall fine\n",
    );
    expect(lines.filter((line) => line.hit)).toHaveLength(5);
    expect(lines).toHaveLength(7);
    expect(lines[1]).toEqual({ text: "  --> <b>src/a.rs</b>", hit: false });
    expect(lines[6]).toEqual({ text: "all fine", hit: false });
  });

  it("markLines copes with empty text", () => {
    expect(markLines("")).toEqual([{ text: "", hit: false }]);
  });
});
