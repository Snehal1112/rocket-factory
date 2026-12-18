import { describe, expect, it } from "vitest";
import {
  announcement,
  clock,
  formatAge,
  formatStamp,
  formatTokens,
  shortType,
  truncate,
  utcText,
  versionLabel,
  versionText,
} from "@/lib/format";

process.env.TZ = "UTC";

describe("formatAge", () => {
  it("formats seconds, minutes, hours and days", () => {
    expect(formatAge(-5)).toBe("0s");
    expect(formatAge(Number.NaN)).toBe("0s");
    expect(formatAge(12.9)).toBe("12s");
    expect(formatAge(180)).toBe("3m");
    expect(formatAge(3900)).toBe("1h 05m");
    expect(formatAge(2 * 86400 + 5)).toBe("2d");
  });
});

describe("formatStamp", () => {
  it("prints the local date and time and is empty for bad input", () => {
    expect(formatStamp(0)).toBe("");
    expect(formatStamp(1792490800)).toBe("2026-10-20 10:06");
    expect(formatStamp(Number.NaN)).toBe("");
    expect(formatStamp("5" as unknown as number)).toBe("");
    expect(formatStamp(-1)).toBe("");
  });
});

describe("clock", () => {
  it("gives hh:mm:ss", () => {
    expect(clock(1760000000)).toMatch(/^\d\d:\d\d:\d\d$/);
  });

  it("shows dashes for a missing or invalid timestamp", () => {
    expect(clock(undefined as unknown as number)).toBe("--:--:--");
    expect(clock("soon" as unknown as number)).toBe("--:--:--");
  });
});

describe("formatTokens", () => {
  it("shortens counts and survives bad numbers", () => {
    expect(formatTokens(950)).toBe("950");
    expect(formatTokens(280000)).toBe("280K");
    expect(formatTokens(1500000)).toBe("1.5M");
    expect(formatTokens(3000000)).toBe("3M");
    expect(formatTokens(-1)).toBe("0");
    expect(formatTokens(Number.NaN)).toBe("0");
    expect(formatTokens("x" as unknown as number)).toBe("0");
  });
});

describe("truncate and shortType", () => {
  it("cuts long text with an ellipsis and tolerates null", () => {
    expect(truncate("abcdef", 4)).toBe("abc…");
    expect(truncate("abc", 4)).toBe("abc");
    expect(truncate(null as unknown as string, 4)).toBe("");
  });

  it("drops the factory prefix of an agent type", () => {
    expect(shortType("factory-builder")).toBe("builder");
    expect(shortType("")).toBe("agent");
  });
});

describe("announcement", () => {
  it("is short and depends only on the level text", () => {
    expect(announcement({ level: "ok", text: "Live, updated 10:00:01" })).toBe("Dashboard is live");
    expect(announcement({ level: "error", text: "Server unreachable" })).toBe("Server unreachable");
  });
});

describe("utcText and version text", () => {
  it("formats a time and rejects a bad one", () => {
    expect(utcText("2026-10-18T00:00:00Z")).toBe("2026-10-18 00:00 UTC");
    expect(utcText("soon")).toBe("");
    expect(utcText(5)).toBe("");
  });

  it("accepts only version-looking text", () => {
    expect(versionText("1.2.3-rc.1+x")).toBe("1.2.3-rc.1+x");
    expect(versionText("<b>")).toBeNull();
    expect(versionText(1)).toBeNull();
  });

  it("names the factoryd version and warns when versions differ", () => {
    const label = versionLabel({ dashboard: "1.0.0", factoryd: "1.1.0" });
    expect(label.text).toBe("v1.1.0");
    expect(label.warn).toBe(true);
    expect(versionLabel({ dashboard: "1.0.0" })).toMatchObject({ text: "v1.0.0", warn: false });
    expect(versionLabel(null)).toEqual({ text: "", title: "", warn: false });
  });
});
