// @vitest-environment node
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

describe("logo", () => {
  it("the_icon_is_the_same_file_as_the_brand_favicon", () => {
    expect(read("../public/favicon.svg")).toBe(read("../../assets/logo/favicon.svg"));
  });

  it("the_page_links_the_icon", () => {
    expect(read("../index.html")).toContain('href="/favicon.svg"');
  });
});
