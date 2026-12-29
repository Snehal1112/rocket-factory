import { expect, type Page, test } from "@playwright/test";
import { type Dashboard, startDashboard } from "./server";

let dashboard: Dashboard;

test.beforeAll(async () => {
  dashboard = await startDashboard({ frontend: "v1", home: true });
});

test.afterAll(async () => {
  await dashboard.stop();
});

// Collects every policy violation and page error, the way policy.e2e.ts does.
async function watchProblems(page: Page): Promise<string[]> {
  const problems: string[] = [];
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("console", (message) => {
    if (message.text().startsWith("violation:")) problems.push(message.text());
  });
  await page.addInitScript(() => {
    document.addEventListener("securitypolicyviolation", (event) => {
      console.error(`violation: ${event.violatedDirective} ${event.blockedURI}`);
    });
  });
  return problems;
}

async function openCost(page: Page) {
  await page.goto(dashboard.url);
  await page.getByRole("button", { name: "Cost of job 003" }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  await expect(page.getByText("$2.93 estimated")).toBeVisible();
}

const bars = ".recharts-bar-rectangle path";

for (const scheme of ["light", "dark"] as const) {
  test(`the_cost_chart_draws_without_csp_violations (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    const problems = await watchProblems(page);
    await openCost(page);

    await expect(page.getByText("Not enough finished jobs to compare yet")).toBeVisible();
    await expect(page.getByRole("table", { name: "Runs" })).toBeVisible();
    await expect(page.getByRole("table", { name: "Runs" }).getByRole("row")).toHaveCount(9);
    await expect(page.locator(bars)).toHaveCount(8);
    const fills = await page
      .locator(bars)
      .evaluateAll((nodes) => nodes.map((node) => getComputedStyle(node).fill));
    expect(fills[0]).not.toBe(fills[3]);
    for (const fill of [fills[0], fills[3]]) {
      expect(fill).not.toBe("none");
      expect(fill).not.toBe("rgb(0, 0, 0)");
    }

    await page.locator(bars).first().hover();
    await expect(page.getByText("claude-sonnet-5-5")).toBeVisible();

    await page.getByRole("tab", { name: "By role" }).click();
    await expect(page.locator(bars)).toHaveCount(3);
    await page.getByRole("tab", { name: "By token type" }).click();
    await expect(page.locator(bars)).toHaveCount(4);
    // Every figure is in the text colour of the dialog, never in the colour of its bar.
    const text = await page.getByRole("dialog").evaluate((node) => getComputedStyle(node).color);
    const figures = await page
      .locator(".recharts-label-list text")
      .evaluateAll((nodes) => nodes.map((node) => getComputedStyle(node).fill));
    expect(figures).toEqual([text, text, text, text]);
    await page.getByRole("tab", { name: "By run" }).click();
    await expect(page.locator(bars)).toHaveCount(8);

    expect(problems).toEqual([]);
  });
}

test("the_cost_dialog_fits_a_phone", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openCost(page);
  const box = await page.getByRole("dialog").boundingBox();
  expect(box).not.toBeNull();
  expect(box?.x).toBeGreaterThanOrEqual(0);
  expect((box?.x ?? 0) + (box?.width ?? 0)).toBeLessThanOrEqual(390);
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
  );
  expect(overflow).toBeLessThanOrEqual(0);
});
