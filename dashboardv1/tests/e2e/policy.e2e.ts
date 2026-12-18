import { expect, test } from "@playwright/test";
import { type Dashboard, startDashboard } from "./server";

// Must equal `CSP` in dashboard/src/server.rs.
const POLICY = "default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";

let dashboard: Dashboard;

test.beforeAll(async () => {
  dashboard = await startDashboard({ frontend: "v1", home: true });
});

test.afterAll(async () => {
  await dashboard.stop();
});

test("the_reply_carries_the_csp_header", async ({ request }) => {
  const reply = await request.get(dashboard.url);
  expect(reply.headers()["content-security-policy"]).toBe(POLICY);
});

test("the_whole_demo_page_runs_without_csp_violations", async ({ page }) => {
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

  await page.goto(dashboard.url);
  const parked = page.locator('article[data-job="003"]');
  await expect(parked).toBeVisible();
  await page.getByText("New job", { exact: true }).click();

  await parked.getByRole("button", { name: "See what went wrong" }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();

  await parked.getByRole("button", { name: "Rework", exact: true }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();

  expect(problems).toEqual([]);
});
