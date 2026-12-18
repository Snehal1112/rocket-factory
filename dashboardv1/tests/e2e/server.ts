import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer as createHttpServer, type Server } from "node:http";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const repo = resolve(import.meta.dirname, "../../..");
const binary = join(repo, "dashboard/target/debug/factory-server");
const seed = join(repo, "dashboard/tests/seed-demo.sh");

// A made-up token. Home mode checks use it, never the real api.token.
export const FAKE_TOKEN = "fake-token-4f9a1c7e2b8d6035";

export type Options = {
  // The old page (`classic`) or the React page (`v1`).
  frontend: "old" | "v1";
  // Home mode against a fake factoryd, instead of one root.
  home?: boolean;
};

export type Dashboard = {
  url: string;
  // Everything the server printed so far.
  log(): string;
  stop(): Promise<void>;
};

// Asks the system for a free local port.
function freePort(): Promise<number> {
  return new Promise((done, fail) => {
    const probe = createServer();
    probe.once("error", fail);
    probe.listen(0, "127.0.0.1", () => {
      const address = probe.address();
      const port = typeof address === "object" && address ? address.port : 0;
      probe.close(() => done(port));
    });
  });
}

// A stand-in for factoryd that holds one project over the seeded root and wants the fake token.
function fakeFactoryd(root: string, port: number): Promise<Server> {
  const project = {
    name: "demo",
    status: "ready",
    stateDir: join(root, ".superpowers/factory"),
    jobsDir: join(root, ".superpowers/sdd"),
  };
  const server = createHttpServer((request, reply) => {
    const path = (request.url ?? "").split("?")[0];
    const answer = (status: number, body: unknown) => {
      reply.writeHead(status, { "Content-Type": "application/json" });
      reply.end(JSON.stringify(body));
    };
    if (request.headers.authorization !== `Bearer ${FAKE_TOKEN}`) return answer(401, {});
    if (path === "/projects") return answer(200, [project]);
    if (path === "/usage") return answer(200, { days: 14 });
    if (path === "/version") return answer(200, { factoryd: "0.0.0", factory: "0.0.0" });
    return answer(404, {});
  });
  return new Promise((ready) => server.listen(port, "127.0.0.1", () => ready(server)));
}

// Seeds a demo root and starts the Rust dashboard on one frontend, in root or home mode.
export async function startDashboard({ frontend, home = false }: Options): Promise<Dashboard> {
  const root = mkdtempSync(join(tmpdir(), "dashboardv1-"));
  execFileSync("bash", [seed, root], { stdio: "ignore" });
  const port = await freePort();
  const args = ["--port", String(port), "--ui", frontend === "v1" ? "v1" : "classic"];
  let factoryd: Server | undefined;
  if (home) {
    const factoryHome = join(root, "home");
    mkdirSync(factoryHome);
    writeFileSync(join(factoryHome, "api.token"), FAKE_TOKEN);
    const apiPort = await freePort();
    factoryd = await fakeFactoryd(root, apiPort);
    args.push("--home", factoryHome, "--api", `127.0.0.1:${apiPort}`);
  } else {
    args.push("--root", root);
  }
  const child = spawn(binary, args, { stdio: ["ignore", "pipe", "pipe"] });
  const url = `http://127.0.0.1:${port}/`;
  let output = "";
  const collect = (chunk: unknown) => {
    output += String(chunk);
  };
  const cleanup = () => {
    factoryd?.close();
    rmSync(root, { recursive: true, force: true });
  };
  await new Promise<void>((ready, fail) => {
    child.stderr.on("data", collect);
    child.stdout.on("data", (chunk) => {
      collect(chunk);
      if (String(chunk).includes(url)) ready();
    });
    child.once("error", fail);
    child.once("exit", (code) => fail(new Error(`dashboard exited with ${code}: ${output}`)));
  }).catch((error) => {
    cleanup();
    throw error;
  });
  child.removeAllListeners("exit");
  return {
    url,
    log: () => output,
    stop: () =>
      new Promise<void>((done) => {
        child.once("exit", () => {
          cleanup();
          done();
        });
        child.kill();
      }),
  };
}
