import { expect, type Page, test } from "@playwright/test";
import { type Dashboard, startDashboard } from "./server";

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

type Card = { id: string; column: number; title: string };

// Each job card with its column and its title. Both pages mark a card with `article[data-job]`
// and put the title in its first paragraph.
async function cards(page: Page, url: string): Promise<Card[]> {
  await page.goto(url);
  await expect(page.locator("article[data-job]").first()).toBeVisible();
  const found = await page.evaluate(() => {
    // The old page also has a status bar in a titled section, which is not a column.
    const columns = [...document.querySelectorAll("section")].filter(
      (section) => section.querySelector(":scope > h2") && !section.closest("#summary"),
    );
    return [...document.querySelectorAll("article[data-job]")].map((card) => ({
      id: card.getAttribute("data-job") ?? "",
      column: columns.indexOf(card.closest("section") as HTMLElement),
      title: card.querySelector(":scope > p")?.textContent?.trim() ?? "",
    }));
  });
  return found.sort((a, b) => a.id.localeCompare(b.id));
}

test("the_new_page_shows_the_same_job_cards_as_the_old", async ({ page }) => {
  const before = await cards(page, oldPage.url);
  const after = await cards(page, newPage.url);
  expect(before.length).toBeGreaterThan(5);
  expect(before.every((card) => card.column >= 0 && card.title !== "")).toBe(true);
  expect(after).toEqual(before);
});
