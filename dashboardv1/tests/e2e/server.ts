import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const repo = resolve(import.meta.dirname, "../../..");
const binary = join(repo, "dashboard/target/debug/factory-server");
const seed = join(repo, "dashboard/tests/seed-demo.sh");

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

// Seeds a demo root and starts the Rust dashboard on the embedded v1 frontend.
export async function startDashboard(): Promise<{ url: string; stop(): Promise<void> }> {
  const root = mkdtempSync(join(tmpdir(), "dashboardv1-"));
  execFileSync("bash", [seed, root], { stdio: "ignore" });
  const port = await freePort();
  const child = spawn(binary, ["--root", root, "--port", String(port), "--ui", "v1"], {
    stdio: ["ignore", "pipe", "pipe"],
  });
  const url = `http://127.0.0.1:${port}/`;
  const cleanup = () => rmSync(root, { recursive: true, force: true });
  await new Promise<void>((ready, fail) => {
    let stderr = "";
    child.stderr.on("data", (chunk) => {
      stderr += chunk;
    });
    child.stdout.on("data", (chunk) => {
      if (String(chunk).includes(url)) ready();
    });
    child.once("error", fail);
    child.once("exit", (code) => fail(new Error(`dashboard exited with ${code}: ${stderr}`)));
  }).catch((error) => {
    cleanup();
    throw error;
  });
  child.removeAllListeners("exit");
  return {
    url,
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
