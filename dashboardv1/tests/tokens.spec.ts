import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

const oldCss = read("../../dashboard/static/dashboard.css");
const tokens = read("../src/styles/tokens.css");
const indexCss = read("../src/styles/index.css");

const EXTRAS_MARK = "/* extras */";

type Vars = Map<string, string>;

// Reads every `--name: value;` declaration in a block of CSS.
function vars(block: string): Vars {
  const found: Vars = new Map();
  for (const m of block.matchAll(/(--[\w-]+)\s*:\s*([^;]+);/g)) {
    found.set(m[1], m[2].trim());
  }
  return found;
}

// Returns the text between the braces that open at `start`.
function braced(css: string, start: number): string {
  const open = css.indexOf("{", start);
  let depth = 0;
  for (let i = open; i < css.length; i++) {
    if (css[i] === "{") depth++;
    if (css[i] === "}" && --depth === 0) return css.slice(open + 1, i);
  }
  throw new Error("unbalanced braces");
}

// Splits a file into its light `:root` block and its dark media block.
function schemes(css: string): { light: Vars; dark: Vars } {
  const media = css.indexOf("@media (prefers-color-scheme: dark)");
  const light = braced(css, css.indexOf(":root"));
  const inner = braced(css, media);
  const dark = braced(inner, inner.indexOf(":root"));
  return { light: vars(light), dark: vars(dark) };
}

function split(css: string): { copied: string; extras: string } {
  const at = css.indexOf(EXTRAS_MARK);
  return at < 0 ? { copied: css, extras: "" } : { copied: css.slice(0, at), extras: css.slice(at) };
}

describe("tokens", () => {
  it("copied_tokens_match_the_old_css", () => {
    const old = schemes(oldCss);
    const mine = schemes(split(tokens).copied);
    expect(old.light.size).toBe(20);
    expect(mine.light).toEqual(old.light);
    expect(old.dark.size).toBe(18);
    expect(mine.dark).toEqual(old.dark);
  });

  it("extras_only_reference_existing_tokens", () => {
    const { copied, extras } = split(tokens);
    expect(extras).not.toBe("");
    const known = schemes(copied).light;
    const extra = schemes(extras);
    for (const block of [extra.light, extra.dark]) {
      expect(block.size).toBeGreaterThan(0);
      for (const [name, value] of block) {
        const refs = [...value.matchAll(/var\((--[\w-]+)\)/g)].map((m) => m[1]);
        expect(refs.length, `${name} must use var()`).toBeGreaterThan(0);
        for (const ref of refs) expect(known.has(ref), `${name} -> ${ref}`).toBe(true);
      }
    }
    expect([...extra.light.keys()].sort()).toEqual(
      [
        "--accent-foreground",
        "--card-foreground",
        "--destructive-foreground",
        "--popover",
        "--popover-foreground",
        "--primary-foreground",
        "--ring",
        "--secondary",
        "--secondary-foreground",
      ].sort(),
    );
  });

  it("dark_follows_the_media_query", () => {
    expect(indexCss).toContain("@custom-variant dark (@media (prefers-color-scheme: dark))");
    expect(indexCss).not.toMatch(/\.dark\b/);
  });
});
