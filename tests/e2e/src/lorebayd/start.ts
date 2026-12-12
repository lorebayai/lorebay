import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { randomBytes } from "node:crypto";
import { createWriteStream } from "node:fs";
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

import {
  addresses,
  builds,
  folderVariable,
  org,
  poolSize,
  type Pool,
} from "./target";

interface Started {
  readonly name: string;
  readonly child: ChildProcess;
  readonly log: string;
}

function start(
  name: string,
  command: string,
  args: string[],
  env: NodeJS.ProcessEnv,
  folder: string,
): Started {
  const log = join(folder, `${name}.log`);
  const output = createWriteStream(log);
  const child = spawn(command, args, {
    env,
    stdio: ["ignore", "pipe", "pipe"],
  });
  child.stdout.pipe(output);
  child.stderr.pipe(output);
  return { name, child, log };
}

async function tail(log: string): Promise<string> {
  const lines = (await readFile(log, "utf8").catch(() => ""))
    .trimEnd()
    .split("\n");
  return lines.slice(-40).join("\n");
}

async function waitFor(
  started: Started,
  address: string,
  ready: (status: number) => boolean,
): Promise<void> {
  const deadline = Date.now() + 90_000;
  while (Date.now() < deadline) {
    if (started.child.exitCode !== null) {
      throw new Error(
        `${started.name} exited ${String(started.child.exitCode)}:\n${await tail(started.log)}`,
      );
    }
    try {
      const response = await fetch(address, { redirect: "manual" });
      if (ready(response.status)) return;
    } catch {
      // Not listening yet.
    }
    await sleep(250);
  }
  throw new Error(
    `${started.name} wasn't ready at ${address} in 90 seconds:\n${await tail(started.log)}`,
  );
}

async function stop({ child }: Started): Promise<void> {
  if (child.exitCode !== null || child.signalCode !== null) return;
  const exited = new Promise((resolve) => child.once("exit", resolve));
  child.kill("SIGTERM");
  const timer = setTimeout(() => child.kill("SIGKILL"), 15_000);
  await exited;
  clearTimeout(timer);
}

function hashPassword(lorebayd: string, password: string): string {
  return execFileSync(lorebayd, ["hash-password"], {
    input: password,
    encoding: "utf8",
  }).trim();
}

async function writeUsers(folder: string, lorebayd: string): Promise<string> {
  const password = randomBytes(24).toString("base64url");
  const usernames = Array.from(
    { length: poolSize },
    (_, index) => `person-${String(index + 1)}`,
  );
  // Every hash in a users file must share Argon2 parameters, so one hash serves the whole pool.
  const passwordHash = hashPassword(lorebayd, password);
  const users = join(folder, "users.json");
  await writeFile(
    users,
    JSON.stringify(
      usernames.map((username) => ({ username, password_hash: passwordHash })),
    ),
    {
      mode: 0o600,
    },
  );
  const pool: Pool = { password, usernames };
  await writeFile(join(folder, "pool.json"), JSON.stringify(pool), {
    mode: 0o600,
  });
  await mkdir(join(folder, "claims"));
  return users;
}

function withoutServerVariables(): NodeJS.ProcessEnv {
  return Object.fromEntries(
    Object.entries(process.env).filter(
      ([name]) => !name.startsWith("LOREBAY__") && !name.startsWith("WEB__"),
    ),
  );
}

/** Starts `lorebayd` and `@lorebay/app` on loopback for one run, and returns their teardown. */
export default async function startLorebayd(): Promise<() => Promise<void>> {
  const at = addresses();
  const { lorebayd, app } = builds();
  const folder = await mkdtemp(join(tmpdir(), "lorebay-journeys-"));
  const started: Started[] = [];
  const teardown = async () => {
    await Promise.all(started.map(stop));
    await rm(folder, { recursive: true, force: true });
  };
  try {
    const users = await writeUsers(folder, lorebayd);
    await mkdir(join(folder, "data"));
    const config = join(folder, "lorebayd.json");
    await writeFile(
      config,
      JSON.stringify({
        database_url:
          process.env.DATABASE_URL ??
          `sqlite:${join(folder, "lorebay.sqlite3")}`,
        data_directory: join(folder, "data"),
        users_file: users,
        listen_address: at.listen,
        internal_listen_address: at.internal,
        render_listen_address: at.render,
        web_process_url: `http://${at.webProcess}`,
        bases: { web: at.web },
        org,
        identity: {
          hash_key: randomBytes(32).toString("hex"),
          // Every journey signs its people in from one address.
          registration_rate_limit: 1000,
          device_rate_limit: 1000,
          device_verification_rate_limit: 1000,
          device_poll_interval_seconds: 1,
        },
      }),
      { mode: 0o600 },
    );

    const standalone = join(app, ".next", "standalone", "apps", "app");
    // Next's standalone output leaves the static files and `public` for its host to place.
    await cp(
      join(app, ".next", "static"),
      join(standalone, ".next", "static"),
      { recursive: true, force: true },
    );
    await cp(join(app, "public"), join(standalone, "public"), {
      recursive: true,
      force: true,
    });

    const server = start(
      "lorebayd",
      lorebayd,
      ["--config", config],
      withoutServerVariables(),
      folder,
    );
    started.push(server);
    await waitFor(server, `${at.web}/readyz`, (status) => status === 200);

    const web = start(
      "web",
      process.execPath,
      [join(standalone, "server.js")],
      {
        ...withoutServerVariables(),
        NODE_ENV: "production",
        NEXT_TELEMETRY_DISABLED: "1",
        HOSTNAME: "127.0.0.1",
        PORT: String(at.webProcessPort),
        WEB__BASES__WEB: at.web,
        WEB__BASES__API: `${at.web}/api`,
        WEB__BASES__MCP: `${at.web}/mcp`,
        WEB__API__URL: `http://${at.internal}`,
        WEB__PROXY__TRUSTED_HOPS: "0",
        NEXT_SERVER_ACTIONS_ENCRYPTION_KEY: randomBytes(32).toString("base64"),
      },
      folder,
    );
    started.push(web);
    await waitFor(web, `http://${at.webProcess}/`, (status) => status < 500);

    process.env[folderVariable] = folder;
    return teardown;
  } catch (error) {
    await teardown();
    throw error;
  }
}
