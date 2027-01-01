import { spawn, type ChildProcess } from "node:child_process";
import { randomBytes } from "node:crypto";
import { appendFileSync, closeSync, openSync } from "node:fs";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { stripVTControlCharacters } from "node:util";

import type { CoreTimer } from "../target";

const root = fileURLToPath(new URL("../../../../", import.meta.url));

export const serverAdmin = "server-admin";
export const localeFixture = process.env.WEB__LOCALE__FIXTURE === "true";

/** Core timers in milliseconds for every server the journey target starts. */
export const journeyTimers = {
  "tasks.claim_lease": 10_000,
  "tasks.advanced.quiet_early": 120_000,
  "tasks.quiet": 180_000,
  "requests.remind_after": 180_000,
  "tasks.lapse": 180_000,
  "emails.advanced.digest_every": 60_000,
  "agents.advanced.flag_unused_after": 300_000,
  "agents.disconnect_unused_after": 600_000,
  "history.advanced.ended_sign_ins": 600_000,
  "agents.advanced.unused_app_after": 300_000,
} as const satisfies Record<CoreTimer, number>;

/** Four loopback ports for server `block`, counted from `LOREBAY_E2E_PORT`: public, internal, render and the web process. */
export function addresses(block = 0) {
  const first = Number(process.env.LOREBAY_E2E_PORT ?? "27180");
  if (!Number.isInteger(first) || first < 1024 || first > 65524) {
    throw new Error("LOREBAY_E2E_PORT must be a port from 1024 to 65524");
  }
  const base = first + 4 * block;
  if (base + 3 > 65535) {
    throw new Error("LOREBAY_E2E_PORT leaves no free ports for another server");
  }
  const at = (offset: number) => `127.0.0.1:${String(base + offset)}`;
  return {
    web: `http://${at(0)}`,
    listen: at(0),
    internal: at(1),
    render: at(2),
    webProcess: at(3),
    ports: [base, base + 1, base + 2, base + 3] as const,
  };
}

export type Addresses = ReturnType<typeof addresses>;

/** The shared web configuration for this server's app and its adapter cases. */
export function webEnvironment(at: Addresses) {
  return {
    WEB__BASES__WEB: at.web,
    WEB__BASES__API: `${at.web}/api`,
    WEB__BASES__MCP: `${at.web}/mcp`,
    WEB__API__URL: `http://${at.internal}`,
    WEB__PROXY__TRUSTED_HOPS: "0",
    // Journeys press a decision as soon as it shows.
    WEB__FORMS__DECISION_PRESS_DELAY: "0ms",
    WEB__LOCALE__FIXTURE: String(localeFixture),
  };
}

/** The builds `moon run root:journeys` makes first. */
export function builds() {
  return {
    lorebayd: localeFixture
      ? join(root, "target", "journeys", "debug", "lorebayd")
      : join(root, "target", "debug", "lorebayd"),
    lorebay: join(root, "target", "debug", "lorebay"),
    app: join(root, "apps", "app"),
  };
}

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
  setupLinkCode?: string;
  started: boolean;
  isClosed: boolean;
}

export async function requireFreePort(port: number): Promise<void> {
  const listener = createServer();
  await new Promise<void>((resolve, reject) => {
    listener.once("error", (error: NodeJS.ErrnoException) => {
      if (error.code === "EADDRINUSE") {
        reject(
          new Error(
            `127.0.0.1:${String(port)} is in use; set LOREBAY_E2E_PORT to the first of twelve free ports`,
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

export function start(
  children: ServerProcess[],
  name: string,
  command: string,
  args: string[],
  env: NodeJS.ProcessEnv,
  folder: string,
  captureSetupLink = false,
): ServerProcess {
  const log = join(folder, `${name}.log`);
  // Readiness must see this process's markers even when a rename reuses a slug.
  const fd = openSync(log, "w");
  try {
    const child = spawn(command, args, {
      cwd: folder,
      env,
      stdio: captureSetupLink ? ["ignore", "pipe", fd] : ["ignore", fd, fd],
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
    if (captureSetupLink && child.stdout) {
      let pending = "";
      child.stdout.setEncoding("utf8");
      child.stdout.on("data", (chunk: string) => {
        pending += chunk;
        const lines = pending.split("\n");
        pending = lines.pop() ?? "";
        for (const line of lines) {
          if (line.startsWith("Setup link for")) {
            const rawUrl = line.split(": ").slice(1).join(": ");
            if (rawUrl) {
              server.setupLinkCode =
                new URL(rawUrl).searchParams.get("code") ?? undefined;
            }
          } else {
            appendFileSync(log, `${line}\n`);
          }
        }
      });
    }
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
    children.push(server);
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

export function daemonReady(log: string, at: Addresses): boolean {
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

export function webReady(log: string): boolean {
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

export async function waitForStartup(
  server: ServerProcess,
  address: string,
  confirmedBy: (log: string) => boolean,
  readyStatus: (status: number) => boolean,
  closing: AbortSignal,
  dependency?: ServerProcess,
): Promise<void> {
  const startup = new AbortController();
  const signal = AbortSignal.any([startup.signal, closing]);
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
          signal,
        ),
      )
      .catch((error: unknown) => ({ child: server, error })),
  ]).finally(() => {
    startup.abort();
  });
  closing.throwIfAborted();
  if (failure) {
    const { child, error } = failure;
    const message = error instanceof Error ? error.message : String(error);
    throw new Error(`${child.name} ${message}:\n${await tail(child.log)}`, {
      cause: error,
    });
  }
}

export async function stop(server: ServerProcess): Promise<void> {
  if (!server.started) await Promise.race([server.spawned, server.closed]);
  if (server.isClosed) return;
  server.child.kill("SIGTERM");
  const timer = setTimeout(() => server.child.kill("SIGKILL"), 15_000);
  try {
    await server.closed;
  } finally {
    clearTimeout(timer);
  }
}

function withoutServerVariables(): NodeJS.ProcessEnv {
  // The daemon reads its overrides in any case and applies them last.
  return Object.fromEntries(
    Object.entries(process.env).filter(
      ([name]) => !/^(lorebay__|web__)/i.test(name),
    ),
  );
}

/** Where `startServer` keeps its files, its ports, its org, its users file and its database. */
export interface ServerOptions {
  /** Holds the config, the logs and the data directory. */
  readonly folder: string;
  readonly at: Addresses;
  readonly org: { readonly slug: string; readonly name: string };
  /** The users file the daemon applies at each start; omit for database accounts. */
  readonly users?: string;
  readonly databaseUrl: string;
  readonly previewBase?: string;
}

/** A started `lorebayd` with its own `@lorebay/app`. */
export interface Server {
  readonly web: string;
  readonly at: Addresses;
  /** Setup link code printed at first start on database accounts. */
  readonly setupLinkCode?: string;
  /** Restarts the daemon with its org's slug set to `slug`; the app, the database and every sign-in stay. */
  renameOrg(slug: string): Promise<void>;
  /** Stops both processes and waits until they exit. */
  stop(): Promise<void>;
}

type Group = Record<string, unknown>;

/** The journey timers as server config's groups hold them. */
export function timerGroups(): Group {
  const root: Group = {};
  for (const [path, ms] of Object.entries(journeyTimers)) {
    const groups = path.split(".");
    const key = groups.pop() ?? path;
    let group = root;
    for (const name of groups) group = (group[name] ??= {}) as Group;
    group[key] = `${String(ms / 1_000)}s`;
  }
  return root;
}

function serverConfig(
  options: ServerOptions,
  org: ServerOptions["org"],
  hashKey: string,
  grantKey: string,
) {
  return {
    database_url: options.databaseUrl,
    data_directory: join(options.folder, "data"),
    ...(options.users !== undefined ? { users_file: options.users } : {}),
    server_admins: [{ name: "Server admin", username: serverAdmin }],
    listen_address: options.at.listen,
    internal_listen_address: options.at.internal,
    render_listen_address: options.at.render,
    web_process_url: `http://${options.at.webProcess}`,
    bases: options.previewBase
      ? { web: options.at.web, previews: options.previewBase }
      : { web: options.at.web },
    previews: { grant_key: grantKey },
    ...(process.env.LOREBAY_E2E_ACHIEVEMENT_REQUESTS === "false" && {
      release: { achievement_requests: false },
    }),
    org,
    audit: true,
    telemetry: { log_format: "json" },
    ...timerGroups(),
    identity:
      options.users === undefined
        ? { hash_key: hashKey, sign_up: "invite_only" }
        : { hash_key: hashKey },
    sign_in: {
      ...(process.env.LOREBAY_E2E_SIGN_IN_FRESH_FOR && {
        fresh_for: process.env.LOREBAY_E2E_SIGN_IN_FRESH_FOR,
      }),
      advanced: {
        // Every journey signs its people in from one address.
        registration: { per_hour: 1000 },
        device: {
          starts_per_minute: 1000,
          wrong_codes_per_minute: 100,
          poll: "1s",
        },
      },
    },
  };
}

/** Starts `lorebayd`, then `@lorebay/app` in front of it; stops both when either fails to start. */
export function startServer(options: ServerOptions): Promise<Server> {
  return startServerUntilClose(options, new AbortController().signal);
}

/** Starts the pair for a worker whose teardown cancels startup and restart. */
export async function startServerUntilClose(
  options: ServerOptions,
  closing: AbortSignal,
): Promise<Server> {
  closing.throwIfAborted();
  const { folder, at } = options;
  const { lorebayd, app } = builds();
  const env = withoutServerVariables();
  const config = join(folder, "lorebayd.json");
  // A restart that keeps the hash key keeps every session and sign-in the server issued.
  const hashKey = randomBytes(32).toString("hex");
  const grantKey = randomBytes(32).toString("hex");
  const children: ServerProcess[] = [];
  const writeConfig = (org: ServerOptions["org"]) =>
    writeFile(
      config,
      JSON.stringify(serverConfig(options, org, hashKey, grantKey)),
      {
        mode: 0o600,
      },
    );
  const startDaemon = async (log: string): Promise<ServerProcess> => {
    closing.throwIfAborted();
    const daemon = start(
      children,
      log,
      lorebayd,
      ["--config", config],
      env,
      folder,
      options.users === undefined,
    );
    await waitForStartup(
      daemon,
      `${at.web}/readyz`,
      (text) => daemonReady(text, at),
      (status) => status === 200,
      closing,
    );
    return daemon;
  };
  const stopAll = async () => {
    await Promise.all(children.map(stop));
  };

  let daemon: ServerProcess;
  try {
    await mkdir(join(folder, "data"), { recursive: true });
    await writeConfig(options.org);
    daemon = await startDaemon("lorebayd");
    closing.throwIfAborted();
    const web = start(
      children,
      "web",
      process.execPath,
      [join(app, ".next", "standalone", "apps", "app", "server.js")],
      {
        ...env,
        NODE_ENV: "production",
        NEXT_TELEMETRY_DISABLED: "1",
        HOSTNAME: "127.0.0.1",
        PORT: String(at.ports[3]),
        ...webEnvironment(at),
        ...(options.previewBase && {
          WEB__BASES__PREVIEWS: options.previewBase,
        }),
        NEXT_SERVER_ACTIONS_ENCRYPTION_KEY: randomBytes(32).toString("base64"),
      },
      folder,
    );
    await waitForStartup(
      web,
      `http://${at.webProcess}/`,
      webReady,
      (status) => status < 500,
      closing,
      daemon,
    );
  } catch (error) {
    await stopAll().catch(() => undefined);
    throw error;
  }
  let renamed = Promise.resolve();
  return {
    web: at.web,
    at,
    setupLinkCode: daemon.setupLinkCode,
    renameOrg(slug) {
      renamed = renamed.then(async () => {
        closing.throwIfAborted();
        try {
          await stop(daemon);
          closing.throwIfAborted();
          await writeConfig({ ...options.org, slug });
          daemon = await startDaemon(`lorebayd-${slug}`);
        } catch (error) {
          await stopAll().catch(() => undefined);
          throw error;
        }
      });
      return renamed;
    },
    stop: stopAll,
  };
}
