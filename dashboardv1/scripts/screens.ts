import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium, type Page } from "@playwright/test";
import { startDashboard } from "../tests/e2e/server";

const SCHEMES = ["light", "dark"] as const;
const FRONTENDS = ["old", "v1"] as const;
const PARKED = 'article[data-job="003"]';

type Shot = (page: Page, file: string) => Promise<unknown>;

// The shots of one page, by name. Each opens what it shows and cleans up after itself.
const SHOTS: Record<string, Shot> = {
  board: (page, file) => page.screenshot({ path: file, fullPage: true }),
  "parked-card": (page, file) => page.locator(PARKED).screenshot({ path: file }),
  "new-job": async (page, file) => {
    await page.getByText("New job", { exact: true }).click();
    await page.screenshot({ path: file });
    await page.getByText("New job", { exact: true }).click();
  },
  "park-dialog": async (page, file) => {
    await page.locator(PARKED).getByRole("button", { name: "See what went wrong" }).click();
    await page.locator("dialog[open]").waitFor();
    await page.screenshot({ path: file });
    await page.keyboard.press("Escape");
  },
  "action-dialog": async (page, file) => {
    await page.locator(PARKED).getByRole("button", { name: "Rework", exact: true }).click();
    await page.locator("dialog[open]").waitFor();
    await page.screenshot({ path: file });
    await page.keyboard.press("Escape");
  },
  costs: (page, file) => page.locator('[aria-label="Cost per job"]').screenshot({ path: file }),
};

const folder = mkdtempSync(join(tmpdir(), "dashboardv1-screens-"));
const browser = await chromium.launch();
try {
  for (const frontend of FRONTENDS) {
    const dashboard = await startDashboard({ frontend, home: true });
    try {
      for (const scheme of SCHEMES) {
        for (const [width, height, suffix] of [
          [1280, 900, ""],
          [390, 844, "-phone"],
        ] as const) {
          const context = await browser.newContext({
            colorScheme: scheme,
            viewport: { width, height },
          });
          const page = await context.newPage();
          await page.goto(dashboard.url);
          await page.locator(PARKED).waitFor();
          // The phone width gets the board only, which is where the layout differs.
          const names = suffix ? ["board"] : Object.keys(SHOTS);
          for (const name of names) {
            await SHOTS[name](page, join(folder, `${frontend}-${scheme}-${name}${suffix}.png`));
          }
          await context.close();
        }
      }
    } finally {
      await dashboard.stop();
    }
  }
} finally {
  await browser.close();
}
console.log(`Screenshots are in ${folder}`);
