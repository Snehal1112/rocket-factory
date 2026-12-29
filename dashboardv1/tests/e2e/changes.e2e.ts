import { expect, type Page, test } from "@playwright/test";
import { type Dashboard, startDashboard } from "./server";

let dashboard: Dashboard;

test.beforeAll(async () => {
  dashboard = await startDashboard({ frontend: "v1", home: true });
});

test.afterAll(async () => {
  await dashboard.stop();
});

const CHANGES = {
  source: "merged",
  commit: "fe221cb",
  files: [
    {
      path: "dashboard/src/job_cost.rs",
      old_path: null,
      status: "added",
      added: 2,
      removed: 0,
      binary: false,
      patch: "@@ -0,0 +1,2 @@\n+//! The estimated cost\n+use std::io::Read;\n",
      cut: false,
    },
    {
      path: "dashboard/src/server.rs",
      old_path: null,
      status: "modified",
      added: 1,
      removed: 1,
      binary: false,
      patch: "@@ -40,2 +40,2 @@\n fn route() {\n-    old();\n+    new();\n",
      cut: false,
    },
  ],
  omitted: 0,
};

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

// The seeded jobs have no head, so job 003 gets one, and the changes reply is a fixed one.
async function stubChanges(page: Page) {
  await page.route("**/api/projects/demo/state", async (route) => {
    const response = await route.fetch();
    const state = await response.json();
    for (const job of state.jobs) {
      if (job.id === "003") job.head = "fe221cb";
    }
    await route.fulfill({ response, json: state });
  });
  await page.route("**/api/projects/demo/jobs/003/changes", (route) =>
    route.fulfill({ json: CHANGES }),
  );
}

for (const scheme of ["light", "dark"] as const) {
  test(`the_changes_panel_draws_without_csp_violations (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    const problems = await watchProblems(page);
    await stubChanges(page);
    await page.goto(dashboard.url);

    const button = page.getByRole("button", { name: "Changes of job 003" });
    await button.click();
    const panel = page.getByRole("dialog");
    await expect(panel).toBeVisible();
    await expect(panel.getByText("2 files")).toBeVisible();
    await expect(panel.getByRole("option", { name: /job_cost\.rs/ })).toBeVisible();
    await expect(panel.getByText("The estimated cost")).toBeVisible();

    await panel.getByRole("option", { name: /server\.rs/ }).click();
    await expect(panel.getByText("new();")).toBeVisible();
    // An added line has a tinted background, and a removed line keeps its mark.
    const tint = await panel
      .getByText("new();")
      .evaluate((node) => getComputedStyle(node.closest("tr") ?? node).backgroundColor);
    expect(tint).not.toBe("rgba(0, 0, 0, 0)");

    await page.keyboard.press("Escape");
    await expect(panel).toBeHidden();
    await expect(button).toBeFocused();

    expect(problems).toEqual([]);
  });
}
