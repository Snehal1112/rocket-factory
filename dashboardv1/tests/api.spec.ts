import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  ApiError,
  detectMode,
  errorText,
  fetchJobCost,
  fetchPark,
  fetchProjects,
  fetchState,
  postApi,
} from "@/api/client";
import { parseState } from "@/api/schemas";
import { budgetStrip, versionLabel } from "@/lib/format";

function fixture(name: string): unknown {
  return JSON.parse(readFileSync(resolve(__dirname, "fixtures", `${name}.json`), "utf8"));
}

function reply(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status });
}

afterEach(() => vi.unstubAllGlobals());

describe("parseState", () => {
  it("an_old_board_parses_with_defaults", () => {
    const state = parseState(fixture("state-old"));
    expect(state.jobs).toHaveLength(1);
    const job = state.jobs[0];
    expect(job?.stage).toBe("build");
    expect(job?.stage_history).toEqual([]);
    expect(job?.series).toBeUndefined();
    expect(job?.gates).toBeUndefined();
    expect(job?.provider).toBeUndefined();
    expect(state.specs).toEqual([]);
    expect(state.drafts).toEqual([]);
  });

  it("the recorded demo state keeps its jobs, specs and drafts", () => {
    const state = parseState(fixture("state-demo"));
    expect(state.jobs.map((j) => j.id)).toEqual(["001", "002", "003", "004"]);
    expect(state.jobs[0]?.series?.total).toBe(3);
    expect(state.jobs[1]?.provider).toBe("codex");
    expect(state.jobs[2]?.last_review?.blockers).toBe(2);
    expect(state.specs[0]?.plans).toHaveLength(2);
    expect(state.drafts.map((d) => d.stale)).toEqual([false, true]);
  });

  it("unknown_fields_are_ignored", () => {
    const state = parseState(fixture("state-unknown"));
    expect(state).not.toHaveProperty("future_field");
    expect(state.jobs[0]).not.toHaveProperty("brand_new_field");
  });

  it("a_bad_optional_value_is_dropped", () => {
    const job = parseState(fixture("state-unknown")).jobs[0];
    expect(job?.tokens).toBeUndefined();
    expect(job?.series).toBeUndefined();
    expect(job?.last_review).toBeUndefined();
    expect(job?.round).toBe(0);
  });

  it("an_unknown_stage_goes_to_the_stray_group", () => {
    expect(parseState(fixture("state-unknown")).jobs[0]?.stage).toBe("teleporting");
  });

  it("a missing or empty reply is an empty view", () => {
    for (const input of [null, undefined, 5, "x", []]) {
      const state = parseState(input);
      expect(state.jobs).toEqual([]);
      expect(state.drafts).toEqual([]);
    }
  });

  it("a bad job entry is dropped and the others stay", () => {
    const state = parseState({ jobs: [5, { id: "1", stage: "build" }, { stage: "build" }] });
    expect(state.jobs.map((j) => j.id)).toEqual(["1"]);
  });

  it("a job without a stage is kept with an empty stage", () => {
    const state = parseState({ jobs: [{ id: "9" }] });
    expect(state.jobs.map((j) => [j.id, j.stage])).toEqual([["9", ""]]);
  });
});

describe("fetchState and fetchProjects", () => {
  it("fetchState reads api/state in root mode", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValue(reply(200, { jobs: [{ id: "1", stage: "build" }] }));
    vi.stubGlobal("fetch", fetchMock);
    const state = await fetchState("root", null);
    expect(fetchMock.mock.calls[0]?.[0]).toBe("api/state");
    expect(state.jobs.map((j) => j.id)).toEqual(["1"]);
  });

  it("fetchState encodes the project in home mode", async () => {
    const fetchMock = vi.fn().mockResolvedValue(reply(200, {}));
    vi.stubGlobal("fetch", fetchMock);
    await fetchState("home", "my.proj-1");
    expect(fetchMock.mock.calls[0]?.[0]).toBe("api/projects/my.proj-1/state");
  });

  it("fetchState refuses a missing or unsafe project in home mode without a request", async () => {
    const fetchMock = vi.fn();
    vi.stubGlobal("fetch", fetchMock);
    for (const project of [null, "..", ".", "a/b", "a b"]) {
      await expect(fetchState("home", project)).rejects.toBeInstanceOf(ApiError);
    }
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("fetchState throws the server's error", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue(reply(502, { error: { code: "api_error", message: "down" } })),
    );
    await expect(fetchState("root", null)).rejects.toMatchObject({
      code: "api_error",
      status: 502,
    });
  });

  it("fetchProjects keeps good entries and drops bad ones", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValue(reply(200, [{ name: "alpha" }, 5, { name: "beta", status: "busy" }]));
    vi.stubGlobal("fetch", fetchMock);
    const projects = await fetchProjects();
    expect(fetchMock.mock.calls[0]?.[0]).toBe("api/projects");
    expect(projects.map((p) => p.name)).toEqual(["alpha", "beta"]);
  });
});

describe("fetchPark", () => {
  it("a plain-text 404 means no details and gives null", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("not found", { status: 404 }));
    vi.stubGlobal("fetch", fetchMock);
    expect(await fetchPark("home", "alpha", "007")).toBeNull();
    expect(fetchMock.mock.calls[0]?.[0]).toBe("api/projects/alpha/jobs/007/park");
  });

  it("a 500 is thrown as an ApiError", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("boom", { status: 500 })));
    const error = await fetchPark("root", null, "007").catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({ code: "api_error", status: 500 });
  });

  it("reads api/jobs/<id>/park in root mode", async () => {
    const fetchMock = vi.fn().mockResolvedValue(reply(200, { kind: "checks-failed", reason: "r" }));
    vi.stubGlobal("fetch", fetchMock);
    const park = await fetchPark("root", null, "7");
    expect(fetchMock.mock.calls[0]?.[0]).toBe("api/jobs/7/park");
    expect(park?.kind).toBe("checks-failed");
  });
});

describe("fetchJobCost", () => {
  const body = {
    runs: [
      {
        role: "builder",
        round: 1,
        provider: "claude",
        model: "claude-sonnet-5-5",
        tokens: { input: 1, cache_write: 2, cache_read: 3, output: 4 },
        micro_usd: { input: 1, cache_write: 2, cache_read: 3, output: 4 },
        approximate: false,
      },
    ],
    total_micro_usd: 10,
    unpriced: 0,
    approximate: 0,
    skipped: 0,
  };

  it("fetch_job_cost_uses_the_mode_path", async () => {
    const fetchMock = vi.fn().mockImplementation(async () => reply(200, body));
    vi.stubGlobal("fetch", fetchMock);
    const cost = await fetchJobCost("root", null, "144");
    expect(fetchMock.mock.calls[0]?.[0]).toBe("api/jobs/144/cost");
    expect(cost.total_micro_usd).toBe(10);
    expect(cost.runs[0]?.micro_usd?.output).toBe(4);
    await fetchJobCost("home", "alpha", "144");
    expect(fetchMock.mock.calls[1]?.[0]).toBe("api/projects/alpha/jobs/144/cost");
  });

  it("a_missing_job_is_an_error", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("no such job", { status: 404 })));
    const error = await fetchJobCost("root", null, "999").catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({ status: 404 });
  });

  it("a_bad_micro_usd_becomes_null", async () => {
    const bad = { ...body, runs: [{ ...body.runs[0], micro_usd: { input: "x" } }] };
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(reply(200, bad)));
    const cost = await fetchJobCost("root", null, "144");
    expect(cost.runs).toHaveLength(1);
    expect(cost.runs[0]?.micro_usd).toBeNull();
    expect(cost.runs[0]?.tokens.cache_write).toBe(2);
  });
});

describe("postApi", () => {
  it("a_write_timeout_is_not_retried", async () => {
    const fetchMock = vi.fn(async () =>
      reply(504, { error: { code: "api_timeout", message: "It may have completed." } }),
    );
    vi.stubGlobal("fetch", fetchMock);
    const error = await postApi("api/projects/p/jobs/001/approve", {}).catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).code).toBe("api_timeout");
    expect((error as ApiError).status).toBe(504);
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it("sends JSON and no browser abort", async () => {
    const fetchMock = vi.fn(async (..._args: [string, RequestInit]) => reply(200, { ok: true }));
    vi.stubGlobal("fetch", fetchMock);
    expect(await postApi("api/x", { note: "a" })).toEqual({ ok: true });
    const init = fetchMock.mock.calls[0]?.[1];
    expect(init?.method).toBe("POST");
    expect(init?.body).toBe('{"note":"a"}');
    expect(init?.signal).toBeUndefined();
  });

  it("sends no body when none is given", async () => {
    const fetchMock = vi.fn(async (..._args: [string, RequestInit]) => reply(200, {}));
    vi.stubGlobal("fetch", fetchMock);
    await postApi("api/x");
    expect(fetchMock.mock.calls[0]?.[1]?.body).toBeUndefined();
  });

  it("passes the server's error code through", async () => {
    vi.stubGlobal("fetch", async () =>
      reply(409, { error: { code: "conflict", message: "busy" } }),
    );
    await expect(postApi("api/x")).rejects.toMatchObject({
      code: "conflict",
      message: "busy",
      status: 409,
    });
  });

  it("maps unauthorized to token_rejected", async () => {
    vi.stubGlobal("fetch", async () =>
      reply(401, { error: { code: "unauthorized", message: "m" } }),
    );
    await expect(postApi("api/x")).rejects.toMatchObject({ code: "token_rejected" });
  });

  it("maps a reply with no error body to api_error", async () => {
    vi.stubGlobal("fetch", async () => new Response("<html>", { status: 500 }));
    await expect(postApi("api/x")).rejects.toMatchObject({
      code: "api_error",
      message: "HTTP 500",
    });
  });

  it("maps a network failure to api_unreachable", async () => {
    vi.stubGlobal("fetch", async () => {
      throw new TypeError("Failed to fetch");
    });
    await expect(postApi("api/x")).rejects.toMatchObject({ code: "api_unreachable", status: 0 });
  });
});

describe("detectMode", () => {
  it("detectMode_is_root_on_404_and_home_on_200", async () => {
    vi.stubGlobal("fetch", async () => reply(404, {}));
    expect(await detectMode()).toBe("root");
    vi.stubGlobal("fetch", async () => reply(200, []));
    expect(await detectMode()).toBe("home");
  });

  it("an error from the project list is thrown, not taken as a mode", async () => {
    vi.stubGlobal("fetch", async () =>
      reply(502, { error: { code: "token_missing", message: "m" } }),
    );
    await expect(detectMode()).rejects.toMatchObject({ code: "token_missing" });
  });
});

describe("errorText", () => {
  const codes = [
    "token_missing",
    "token_rejected",
    "api_unreachable",
    "api_timeout",
    "api_error",
    "forbidden",
    "unsupported_media_type",
  ];
  for (const code of codes) {
    it(`shows the code ${code} and the message`, () => {
      expect(errorText({ error: { code, message: "m" } }, 502)).toBe(`${code}: m`);
    });
  }

  it("shows the stable code and the message", () => {
    expect(errorText({ error: { code: "conflict", message: "busy" } }, 409)).toBe("conflict: busy");
  });

  it("falls back to the HTTP status", () => {
    expect(errorText(null, 500)).toBe("HTTP 500");
    expect(errorText({ nope: 1 }, 400)).toBe("HTTP 400");
  });
});

const budget = (limit: unknown, used: unknown, resetsAt = "2026-10-18T00:00:00Z") => ({
  days: 14,
  projects: [],
  dailyBudget: { limit, used, resetsAt },
});

describe("budgetStrip", () => {
  it("is none without a dailyBudget", () => {
    expect(budgetStrip({ days: 14, projects: [] }).level).toBe("none");
    expect(budgetStrip(null).level).toBe("none");
    expect(budgetStrip({ dailyBudget: null }).level).toBe("none");
    expect(budgetStrip(budget(0, 5)).level).toBe("none");
    expect(budgetStrip(budget("x", 5)).level).toBe("none");
    expect(budgetStrip(budget(100, -1)).level).toBe("none");
    expect(budgetStrip({ days: 1 }).text).toBe("");
  });

  it("levels follow the share used", () => {
    expect(budgetStrip(budget(100, 79)).level).toBe("ok");
    expect(budgetStrip(budget(100, 0)).level).toBe("ok");
    expect(budgetStrip(budget(100, 80)).level).toBe("warn");
    expect(budgetStrip(budget(100, 99)).level).toBe("warn");
    expect(budgetStrip(budget(100, 100)).level).toBe("stop");
    expect(budgetStrip(budget(100, 250)).level).toBe("stop");
  });

  it("formats counts and shows the reset time in UTC", () => {
    const strip = budgetStrip(budget(5000000, 1234567));
    expect(strip.text).toMatch(/1,234,567/);
    expect(strip.text).toMatch(/5,000,000/);
    expect(strip.text).toMatch(/24%/);
    expect(strip.text).toMatch(/2026-10-18 00:00 UTC/);
  });

  it("says new runs are waiting at the limit", () => {
    const strip = budgetStrip(budget(100, 100));
    expect(strip.text).toMatch(/New runs are waiting/);
    expect(strip.text).toMatch(/2026-10-18 00:00 UTC/);
  });

  it("text holds numbers and a fixed phrase only", () => {
    const hostile = budgetStrip(budget(100, 50, "<img src=x onerror=1>"));
    expect(hostile.text).not.toMatch(/[<>"&]/);
    expect(hostile.text).not.toContain("img");
    const odd = budgetStrip({
      dailyBudget: { limit: "<b>100</b>", used: "<i>1</i>", resetsAt: "<x>" },
    });
    expect(odd.level).toBe("none");
    expect(odd.text).not.toMatch(/[<>]/);
  });
});

describe("versionLabel", () => {
  it("shows the dashboard version in root mode", () => {
    expect(versionLabel({ dashboard: "0.1.6" })).toEqual({
      text: "v0.1.6",
      title: "dashboard 0.1.6",
      warn: false,
    });
  });

  it("shows the factoryd version and lists all three in home mode", () => {
    const label = versionLabel({ dashboard: "0.1.6", factoryd: "0.1.6", factory: "0.1.6" });
    expect(label.text).toBe("v0.1.6");
    expect(label.title).toBe("dashboard 0.1.6, factoryd 0.1.6, factory 0.1.6");
    expect(label.warn).toBe(false);
  });

  it("warns when the versions differ", () => {
    const label = versionLabel({ dashboard: "0.1.6", factoryd: "0.1.7", factory: "0.1.6" });
    expect(label.text).toBe("v0.1.7");
    expect(label.warn).toBe(true);
    expect(label.title).toMatch(/The versions differ/);
  });

  it("adds why a version is missing", () => {
    const label = versionLabel({
      dashboard: "0.1.6",
      apiError: "factoryd is down",
      factoryError: "no binary",
    });
    expect(label.text).toBe("v0.1.6");
    expect(label.warn).toBe(false);
    expect(label.title).toMatch(/factory: no binary/);
    expect(label.title).toMatch(/factoryd is down/);
  });

  it("ignores replies without a sane dashboard version", () => {
    expect(versionLabel(null).text).toBe("");
    expect(versionLabel({}).text).toBe("");
    expect(versionLabel({ dashboard: "<b>x</b>" }).text).toBe("");
    expect(versionLabel({ dashboard: "0.1.6", factoryd: "<i>" }).text).toBe("v0.1.6");
  });
});
