import { expect, test } from "@playwright/test";
import { startDashboard } from "./server";

// Must equal `CSP` in dashboard/src/server.rs.
const POLICY = "default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";

let dashboard: Awaited<ReturnType<typeof startDashboard>>;

test.beforeAll(async () => {
  dashboard = await startDashboard();
});

test.afterAll(async () => {
  await dashboard.stop();
});

test("the_reply_carries_the_csp_header", async ({ request }) => {
  const reply = await request.get(dashboard.url);
  expect(reply.headers()["content-security-policy"]).toBe(POLICY);
});

test("dialog_tabs_and_toast_run_under_the_csp", async ({ page }) => {
  const problems: string[] = [];
  page.on("console", (message) => {
    if (message.type() === "error" || message.type() === "warning") problems.push(message.text());
  });
  await page.addInitScript(() => {
    document.addEventListener("securitypolicyviolation", (event) => {
      console.error(`violation: ${event.violatedDirective} ${event.blockedURI}`);
    });
  });

  await page.goto(dashboard.url);
  await page.getByRole("button", { name: "Open dialog" }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();

  await page.getByRole("tab", { name: "Two" }).click();
  await expect(page.getByText("Second panel")).toBeVisible();

  await page.getByRole("button", { name: "Fire toast" }).click();
  await expect(page.getByText("Spike toast")).toBeVisible();

  expect(problems).toEqual([]);
});
