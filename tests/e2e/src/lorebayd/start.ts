import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { randomBytes } from "node:crypto";
import { closeSync, openSync } from "node:fs";
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { stripVTControlCharacters } from "node:util";

import {
  addresses,
  builds,
  folderVariable,
  org,
  poolSize,
  type Pool,
} from "./target";

interface Exit {
  readonly code: number | null;
  readonly signal: NodeJS.Signals | null;
}

interface ServerProcess {
  readonly name: string;
  readonly child: ChildProcess;
  readonly log: string;
  readonly spawned: Promise<number>;
  readonly ended: Promise<string>;
  readonly closed: Promise<Exit>;
  started: boolean;
  isClosed: boolean;
}

async function requireFreePort(port: number): Promise<void> {
  const listener = createServer();
  await new Promise<void>((resolve, reject) => {
    listener.once("error", (error: NodeJS.ErrnoException) => {
      if (error.code === "EADDRINUSE") {
        reject(
          new Error(
            `127.0.0.1:${String(port)} is in use; set LOREBAY_E2E_PORT to the first of four free ports`,
          ),
        );
      } else {
        reject(error);
      }
    });
    listener.listen(port, "127.0.0.1", () => {
      listener.close((error) => {
        if (error) reject(error);
        else resolve();
      });
    });
  });
}

function start(
  name: string,
  command: string,
  args: string[],
  env: NodeJS.ProcessEnv,
  folder: string,
): ServerProcess {
  const log = join(folder, `${name}.log`);
  const fd = openSync(log, "a");
  try {
    const child = spawn(command, args, {
      cwd: folder,
      env,
      stdio: ["ignore", fd, fd],
    });
    const spawned = Promise.withResolvers<number>();
    const ended = Promise.withResolvers<string>();
    const closed = Promise.withResolvers<Exit>();
    const server: ServerProcess = {
      name,
      child,
      log,
      spawned: spawned.promise,
      ended: ended.promise,
      closed: closed.promise,
      started: false,
      isClosed: false,
    };
    child.once("spawn", () => {
      server.started = true;
      spawned.resolve(performance.now());
    });
    child.on("error", (error) => {
      const how = server.started ? "failed" : "failed to launch";
      ended.resolve(`${how}: ${error.message}`);
    });
    child.once("close", (code, signal) => {
      server.isClosed = true;
      closed.resolve({ code, signal });
      ended.resolve(
        signal ? `terminated by ${signal}` : `exited with code ${String(code)}`,
      );
    });
    return server;
  } finally {
    closeSync(fd);
  }
}

async function tail(log: string): Promise<string> {
  const lines = (await readFile(log, "utf8").catch(() => ""))
    .trimEnd()
    .split("\n");
  return lines.slice(-40).join("\n");
}

function daemonReady(log: string, at: ReturnType<typeof addresses>): boolean {
  let listening = false;
  for (const line of log.split("\n")) {
    let entry: {
      fields?: {
        message?: string;
        listen_address?: string;
        internal_listen_address?: string;
        render_listen_address?: string;
      };
    } | null;
    try {
      entry = JSON.parse(line) as typeof entry;
    } catch {
      continue;
    }
    const fields = entry?.fields;
    if (fields?.message === "listening") {
      listening =
        fields.listen_address === at.listen &&
        fields.internal_listen_address === at.internal &&
        fields.render_listen_address === at.render;
    }
    if (fields?.message === "ready" && listening) return true;
  }
  return false;
}

function webReady(log: string): boolean {
  return /^✓ Ready in\b/m.test(stripVTControlCharacters(log));
}

async function probeWhenReady(
  log: string,
  address: string,
  confirmedBy: (log: string) => boolean,
  readyStatus: (status: number) => boolean,
  deadline: number,
  startup: AbortSignal,
): Promise<void> {
  const remaining = Math.max(0, Math.floor(deadline - performance.now()));
  const timeLimit = AbortSignal.timeout(remaining);
  const signal = AbortSignal.any([startup, timeLimit]);
  let confirmed = false;
  try {
    while (performance.now() < deadline) {
      signal.throwIfAborted();
      confirmed ||= confirmedBy(
        await readFile(log, { encoding: "utf8", signal }),
      );
      if (confirmed && performance.now() < deadline) {
        try {
          const response = await fetch(address, { redirect: "manual", signal });
          void response.body?.cancel().catch(() => undefined);
          if (readyStatus(response.status) && performance.now() < deadline)
            return;
        } catch {
          // A server can log that it is listening before it accepts requests.
        }
      }
      await sleep(250, undefined, { signal });
    }
  } catch (error) {
    if (!timeLimit.aborted) throw error;
  }
  throw new Error(`wasn't ready at ${address} in 90 seconds`);
}

async function waitForStartup(
  server: ServerProcess,
  address: string,
  confirmedBy: (log: string) => boolean,
  readyStatus: (status: number) => boolean,
  dependency?: ServerProcess,
): Promise<void> {
  const startup = new AbortController();
  const watched = dependency ? [server, dependency] : [server];
  const failure = await Promise.race([
    ...watched.map((child) =>
      child.ended.then((how) => ({ child, error: new Error(how) })),
    ),
    server.spawned
      .then((at) =>
        probeWhenReady(
          server.log,
          address,
          confirmedBy,
          readyStatus,
          at + 90_000,
          startup.signal,
        ),
      )
      .catch((error: unknown) => ({ child: server, error })),
  ]).finally(() => {
    startup.abort();
  });
  if (failure) {
    const { child, error } = failure;
    const message = error instanceof Error ? error.message : String(error);
    throw new Error(`${child.name} ${message}:\n${await tail(child.log)}`, {
      cause: error,
    });
  }
}

async function stop(server: ServerProcess): Promise<void> {
  if (!server.started || server.isClosed) return;
  server.child.kill("SIGTERM");
  const timer = setTimeout(() => server.child.kill("SIGKILL"), 15_000);
  try {
    await server.closed;
  } finally {
    clearTimeout(timer);
  }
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
  // The daemon reads its overrides in any case and applies them last.
  return Object.fromEntries(
    Object.entries(process.env).filter(
      ([name]) => !/^(lorebay__|web__)/i.test(name),
    ),
  );
}

/** Starts `lorebayd` and `@lorebay/app` on loopback for one run, and returns their teardown. */
export default async function startLorebayd(): Promise<() => Promise<void>> {
  const at = addresses();
  const { lorebayd, app } = builds();
  const folder = await mkdtemp(join(tmpdir(), "lorebay-journeys-"));
  const children: ServerProcess[] = [];
  const teardown = async () => {
    await Promise.all(children.map(stop));
    await rm(folder, { recursive: true, force: true });
  };
  try {
    // Another run answering on these ports would receive this run's credentials.
    for (const portNumber of at.ports) await requireFreePort(portNumber);
    const users = await writeUsers(folder, lorebayd);
    await mkdir(join(folder, "data"));
    const config = join(folder, "lorebayd.json");
    await writeFile(
      config,
      JSON.stringify({
        // An empty value, as a CI matrix sets for SQLite, picks SQLite too.
        database_url:
          process.env.DATABASE_URL ||
          `sqlite:${join(folder, "lorebay.sqlite3")}`,
        data_directory: join(folder, "data"),
        users_file: users,
        listen_address: at.listen,
        internal_listen_address: at.internal,
        render_listen_address: at.render,
        web_process_url: `http://${at.webProcess}`,
        bases: { web: at.web },
        org,
        telemetry: { log_format: "json" },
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

    const env = withoutServerVariables();
    const server = start(
      "lorebayd",
      lorebayd,
      ["--config", config],
      env,
      folder,
    );
    children.push(server);
    await waitForStartup(
      server,
      `${at.web}/readyz`,
      (log) => daemonReady(log, at),
      (status) => status === 200,
    );

    const web = start(
      "web",
      process.execPath,
      [join(standalone, "server.js")],
      {
        ...env,
        NODE_ENV: "production",
        NEXT_TELEMETRY_DISABLED: "1",
        HOSTNAME: "127.0.0.1",
        PORT: String(at.ports[3]),
        WEB__BASES__WEB: at.web,
        WEB__BASES__API: `${at.web}/api`,
        WEB__BASES__MCP: `${at.web}/mcp`,
        WEB__API__URL: `http://${at.internal}`,
        WEB__PROXY__TRUSTED_HOPS: "0",
        NEXT_SERVER_ACTIONS_ENCRYPTION_KEY: randomBytes(32).toString("base64"),
      },
      folder,
    );
    children.push(web);
    await waitForStartup(
      web,
      `http://${at.webProcess}/`,
      webReady,
      (status) => status < 500,
      server,
    );

    process.env[folderVariable] = folder;
    return teardown;
  } catch (error) {
    await teardown().catch(() => undefined);
    throw error;
  }
}
