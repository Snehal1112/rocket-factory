import { isSafeProject } from "@/lib/actions";
import {
  budgetSchema,
  changesSchema,
  jobCostSchema,
  parkSchema,
  parseObject,
  parseState,
  projectsSchema,
  versionSchema,
} from "./schemas";
import type {
  BudgetUsage,
  Changes,
  JobCost,
  Mode,
  ParkView,
  Project,
  StateView,
  VersionReply,
} from "./types";

export class ApiError extends Error {
  readonly code: string;
  readonly status: number;

  constructor(code: string, message: string, status: number) {
    super(message);
    this.name = "ApiError";
    this.code = code;
    this.status = status;
  }
}

// The code and message of an API error body, or null when the body has none.
function errorFields(data: unknown): { code: string; message: string } | null {
  const error = (data as { error?: { code?: unknown; message?: unknown } } | null)?.error;
  if (typeof error?.code !== "string") return null;
  return { code: error.code, message: typeof error.message === "string" ? error.message : "" };
}

// The stable code and the message of an API error, else the HTTP status.
export function errorText(data: unknown, status: number): string {
  const error = errorFields(data);
  return error ? `${error.code}: ${error.message}`.trim() : `HTTP ${status}`;
}

const TOKEN_REJECTED =
  "The factory API rejected the dashboard token. Check that --home and --api name the same factoryd.";

// Turns a failed reply into an ApiError. The server's own code is passed through.
async function failure(response: Response): Promise<ApiError> {
  const error = errorFields(await readJson(response));
  if (!error) return new ApiError("api_error", `HTTP ${response.status}`, response.status);
  if (error.code === "unauthorized") {
    return new ApiError("token_rejected", TOKEN_REJECTED, response.status);
  }
  return new ApiError(error.code, error.message, response.status);
}

async function readJson(response: Response): Promise<unknown> {
  try {
    return await response.json();
  } catch {
    return null;
  }
}

// A transport problem: the dashboard server could not be reached at all.
function unreachable(error: unknown): ApiError {
  const reason = error instanceof Error ? error.message : "the request failed";
  return new ApiError(
    "api_unreachable",
    `${reason}. Check that the dashboard server is running.`,
    0,
  );
}

async function send(path: string, init: RequestInit): Promise<Response> {
  try {
    return await fetch(path, init);
  } catch (error) {
    throw unreachable(error);
  }
}

// A reply that is not a JSON error body keeps its own text, for routes that answer in plain text.
async function plainFailure(response: Response): Promise<ApiError> {
  const copy = response.clone();
  const error = await failure(response);
  const message = error.code === "api_error" ? (await copy.text()).trim() : "";
  return message === "" ? error : new ApiError("api_error", message, response.status);
}

async function getJson(path: string, plainErrors = false): Promise<unknown> {
  const response = await send(path, { cache: "no-store" });
  if (!response.ok) throw await (plainErrors ? plainFailure(response) : failure(response));
  return readJson(response);
}

// Writes go through the dashboard server, which adds the token. The browser sets no abort and never
// retries: the server ends a write at 70 seconds and says it may have completed.
export async function postApi(path: string, body?: unknown): Promise<unknown> {
  const init: RequestInit = { method: "POST", headers: { "Content-Type": "application/json" } };
  if (body !== undefined) init.body = JSON.stringify(body);
  const response = await send(path, init);
  if (!response.ok) throw await failure(response);
  return readJson(response);
}

// 200 on the project list means home mode, 404 means a single root.
export async function detectMode(): Promise<Mode> {
  const response = await send("api/projects", { cache: "no-store" });
  if (response.status === 404) return "root";
  if (!response.ok) throw await failure(response);
  return "home";
}

// The API base of a project. A name that is no safe path part is refused before any request.
function projectBase(mode: Mode, project: string | null): string {
  if (mode !== "home") return "api";
  if (!isSafeProject(project)) {
    throw new ApiError("api_error", "The project name is not valid.", 0);
  }
  return `api/projects/${encodeURIComponent(project)}`;
}

export async function fetchProjects(): Promise<Project[]> {
  return projectsSchema.parse(await getJson("api/projects"));
}

export async function fetchState(mode: Mode, project: string | null): Promise<StateView> {
  return parseState(await getJson(`${projectBase(mode, project)}/state`));
}

export async function fetchBudget(): Promise<BudgetUsage> {
  return parseObject(budgetSchema, await getJson("api/usage"));
}

export async function fetchVersion(): Promise<VersionReply> {
  return parseObject(versionSchema, await getJson("api/version"));
}

// A 404 means no details were recorded for the job, which is not an error.
export async function fetchPark(
  mode: Mode,
  project: string | null,
  id: string,
): Promise<ParkView | null> {
  const path = `${projectBase(mode, project)}/jobs/${encodeURIComponent(id)}/park`;
  try {
    return parseObject(parkSchema, await getJson(path));
  } catch (error) {
    if (error instanceof ApiError && error.status === 404) return null;
    throw error;
  }
}

// Unlike park, a 404 is an error: the job is not on the board.
export async function fetchJobCost(
  mode: Mode,
  project: string | null,
  id: string,
): Promise<JobCost> {
  const path = `${projectBase(mode, project)}/jobs/${encodeURIComponent(id)}/cost`;
  return parseObject(jobCostSchema, await getJson(path));
}

// The route answers an error in plain text, such as "No changes recorded for this job".
export async function fetchChanges(
  mode: Mode,
  project: string | null,
  id: string,
): Promise<Changes> {
  const path = `${projectBase(mode, project)}/jobs/${encodeURIComponent(id)}/changes`;
  return parseObject(changesSchema, await getJson(path, true));
}
