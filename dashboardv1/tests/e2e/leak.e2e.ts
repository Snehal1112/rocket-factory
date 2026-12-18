import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { type Dashboard, FAKE_TOKEN, startDashboard } from "./server";

const dist = resolve(import.meta.dirname, "../../dist");
const API_PATHS = ["/api/projects", "/api/projects/demo/state", "/api/usage", "/api/version"];

let dashboard: Dashboard;

test.beforeAll(async () => {
  dashboard = await startDashboard({ frontend: "v1", home: true });
});

test.afterAll(async () => {
  await dashboard.stop();
});

// Every file under a folder, as a path.
function filesUnder(folder: string): string[] {
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) =>
    entry.isDirectory() ? filesUnder(join(folder, entry.name)) : [join(folder, entry.name)],
  );
}

test("no_built_asset_contains_the_token", () => {
  const files = filesUnder(dist);
  expect(files.length).toBeGreaterThan(0);
  for (const file of files) {
    expect(readFileSync(file).includes(FAKE_TOKEN), file).toBe(false);
  }
});

test("no_page_reply_or_header_contains_the_token", async ({ request }) => {
  const page = await request.get(dashboard.url);
  const assets = [...(await page.text()).matchAll(/(?:src|href)="(\/[^"]+)"/g)].map(
    (match) => match[1],
  );
  expect(assets.length).toBeGreaterThan(0);
  const paths = ["/", ...assets, ...API_PATHS];
  for (const path of paths) {
    const reply = await request.get(new URL(path, dashboard.url).href);
    expect(reply.ok(), path).toBe(true);
    const headers = JSON.stringify(reply.headers());
    expect(headers.includes(FAKE_TOKEN), `${path} headers`).toBe(false);
    expect((await reply.body()).includes(FAKE_TOKEN), path).toBe(false);
  }
  expect(dashboard.log().includes(FAKE_TOKEN)).toBe(false);
});
