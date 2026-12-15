import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { appendFileSync, mkdirSync } from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { test as shared, type Target } from "../index";
import { startBackend, type Variant } from "./backend";

type Run = Awaited<ReturnType<typeof startHost>>;
async function startHost(variant: Variant, output: string) {
  const backend = await startBackend(variant);
  const listener = createServer();
  listener.listen(0, "127.0.0.1");
  await once(listener, "listening");
  const address = listener.address();
  if (!address || typeof address === "string")
    throw new Error("Missing web address");
  await new Promise<void>((resolve) =>
    listener.close(() => {
      resolve();
    }),
  );
  const web = `http://127.0.0.1:${String(address.port)}`;
  backend.setWeb(web);
  mkdirSync(output, { recursive: true });
  const log = join(output, `host-${variant}.log`);
  const directory = fileURLToPath(
    new URL("../../../host-pages/", import.meta.url),
  );
  const child = spawn(
    process.execPath,
    [
      join(directory, "node_modules/next/dist/bin/next"),
      "dev",
      "--hostname",
      "127.0.0.1",
      "--port",
      String(address.port),
    ],
    {
      cwd: directory,
      detached: true,
      env: {
        ...process.env,
        NODE_ENV: "development",
        NEXT_TELEMETRY_DISABLED: "1",
        WEB__FIXTURE__VARIANT: variant,
        WEB__BASES__WEB: web,
        WEB__BASES__API: backend.origin,
        WEB__BASES__MCP: backend.origin + "/mcp",
        WEB__BASES__PREVIEWS: web,
        WEB__API__URL: backend.origin,
        WEB__PROXY__TRUSTED_HOPS: "0",
        NEXT_SERVER_ACTIONS_ENCRYPTION_KEY: randomBytes(32).toString("base64"),
      },
      stdio: ["ignore", "pipe", "pipe"],
    },
  );
  const exited = new Promise<void>((resolve) => {
    child.once("close", () => {
      resolve();
    });
    child.once("error", () => {
      resolve();
    });
  });
  let closed = false;
  const close = async () => {
    if (closed) return;
    closed = true;
    if (child.pid && child.exitCode === null) {
      child.kill("SIGTERM");
      const timer = setTimeout(() => {
        if (child.pid) process.kill(-child.pid, "SIGKILL");
      }, 15_000);
      await exited.finally(() => {
        clearTimeout(timer);
      });
    }
    await backend.close();
  };
  try {
    await new Promise<void>((resolve, reject) => {
      let text = "";
      const timer = setTimeout(() => {
        reject(new Error(`Host startup timed out: ${log}`));
      }, 90_000);
      const observe = (chunk: Buffer) => {
        appendFileSync(log, chunk);
        text += chunk.toString();
        if (text.includes("Ready in")) {
          clearTimeout(timer);
          resolve();
        }
      };
      child.stdout.on("data", observe);
      child.stderr.on("data", observe);
      child.once("error", (error) => {
        clearTimeout(timer);
        reject(error);
      });
      child.once("close", () => {
        clearTimeout(timer);
        reject(new Error(`Host exited during startup: ${log}`));
      });
    });
    const org = {
      slug: "sample-team",
      name: "Sample team",
      people: [{ username: "person", password: "fixture-password" }],
    };
    const target: Target = {
      bases: backend.origin,
      cli: "",
      authority: {},
      expected: ["surface.web", "surface.sign_in"],
      facts: {},
      makeOrg: () => Promise.resolve(org),
      renameOrg: () => Promise.reject(new Error("No rename in this fixture")),
      close,
    };
    return { backend, target, close };
  } catch (error) {
    await close();
    throw error;
  }
}

export const test = shared.extend<object, { variant: Variant; hostRun: Run }>({
  variant: ["rail", { scope: "worker", option: true }],
  hostRun: [
    async ({ variant }, use, worker) => {
      const run = await startHost(variant, worker.project.outputDir);
      try {
        await use(run);
      } finally {
        await run.close();
      }
    },
    { scope: "worker" },
  ],
  target: [
    async ({ hostRun }, use) => {
      await use(hostRun.target);
    },
    { scope: "worker" },
  ],
});
test.beforeEach(({ hostRun }) => {
  hostRun.backend.reset();
});
