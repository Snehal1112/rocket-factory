import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { type Browser, expect, test } from "@playwright/test";
import { type Dashboard, startDashboard } from "./server";

const oldCss = join(resolve(import.meta.dirname, "../../.."), "dashboard/static/dashboard.css");

// Every custom property the old page declares on the root, once each. Others, like `--stage`, are
// set per card and have no value on the root.
const TOKENS = [
  ...new Set(
    [...readFileSync(oldCss, "utf8").matchAll(/:root\s*\{([^}]*)\}/g)].flatMap(
      (block) => block[1].match(/--[\w-]+(?=\s*:)/g) ?? [],
    ),
  ),
];

let oldPage: Dashboard;
let newPage: Dashboard;

test.beforeAll(async () => {
  oldPage = await startDashboard({ frontend: "old" });
  newPage = await startDashboard({ frontend: "v1" });
});

test.afterAll(async () => {
  await oldPage.stop();
  await newPage.stop();
});

// The resolved value of each token on a page. A probe element takes the token as a colour, a font
// or a length, so the build's rewriting of number text does not count as a difference.
const PROPERTY: Record<string, string> = { "--font": "fontFamily", "--radius": "width" };
async function read(browser: Browser, url: string, scheme: "light" | "dark") {
  const context = await browser.newContext({ colorScheme: scheme });
  const page = await context.newPage();
  await page.goto(url);
  await expect(page.locator("article[data-job]").first()).toBeVisible();
  const values = await page.evaluate(
    ([names, properties]) => {
      // A block element, because an inline one reports `auto` for its width.
      const probe = document.documentElement.appendChild(document.createElement("div"));
      probe.style.display = "block";
      const resolve = (name: string) => {
        const property = properties[name] ?? "color";
        probe.style[property as "color"] = `var(${name})`;
        return getComputedStyle(probe)[property as "color"];
      };
      const resolved = Object.fromEntries(names.map((name) => [name, resolve(name)]));
      probe.remove();
      return resolved;
    },
    [TOKENS, PROPERTY] as const,
  );
  await context.close();
  return values;
}

async function compare(browser: Browser, scheme: "light" | "dark") {
  const before = await read(browser, oldPage.url, scheme);
  const after = await read(browser, newPage.url, scheme);
  expect(Object.values(before).every(Boolean)).toBe(true);
  expect(before["--radius"]).not.toBe("auto");
  expect(after).toEqual(before);
}

test("tokens_match_in_light", async ({ browser }) => {
  await compare(browser, "light");
});

test("tokens_match_in_dark", async ({ browser }) => {
  await compare(browser, "dark");
});
