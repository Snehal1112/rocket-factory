import { expect, test } from "@playwright/test";
import { type Dashboard, startDashboard } from "./server";

let dashboard: Dashboard;

test.beforeAll(async () => {
  dashboard = await startDashboard({ frontend: "v1" });
});

test.afterAll(async () => {
  await dashboard.stop();
});

test("a_bottom_arrow_shows_the_top_of_the_next_page", async ({ page }) => {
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
  // The demo seed has one merged job, so 24 more make 25 and three pages.
  await page.route("**/api/state", async (route) => {
    const response = await route.fetch();
    const state = await response.json();
    const more = Array.from({ length: 24 }, (_, i) => ({
      id: String(101 + i),
      stage: "merged",
      feature: `Old job ${101 + i}`,
      stage_since: 1000 + i,
    }));
    await route.fulfill({ response, json: { ...state, jobs: [...state.jobs, ...more] } });
  });
  await page.goto(dashboard.url);
  const heading = page.getByRole("heading", { name: /^Merged/ });
  const bottom = page.getByRole("navigation", { name: "Merged pages, bottom" });
  await expect(bottom.getByText("Page 1 of 3")).toBeVisible();
  await bottom.scrollIntoViewIfNeeded();
  await expect(heading).not.toBeInViewport();
  await bottom.getByRole("button", { name: "Go to next page" }).click();
  await expect(bottom.getByText("Page 2 of 3")).toBeAttached();
  await expect(heading).toBeInViewport();
  expect(problems).toEqual([]);
});
