import { spawn, type ChildProcess } from "node:child_process";
import { randomBytes } from "node:crypto";
import { closeSync, openSync } from "node:fs";
import {
  mkdir,
  readFile,
  readdir,
  rename,
  rm,
  writeFile,
} from "node:fs/promises";
import { createServer } from "node:net";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { stripVTControlCharacters } from "node:util";

const root = fileURLToPath(new URL("../../../../", import.meta.url));

/** Four loopback ports for server `block`, counted from `LOREBAY_E2E_PORT`: public, internal, render and the web process. */
export function addresses(block = 0) {
  const first = Number(process.env.LOREBAY_E2E_PORT ?? "47180");
  if (!Number.isInteger(first) || first < 1024 || first > 65528) {
    throw new Error("LOREBAY_E2E_PORT must be a port from 1024 to 65528");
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

/** The builds `moon run tests/e2e:journeys` makes first. */
export function builds() {
  return {
    lorebayd: join(root, "target", "debug", "lorebayd"),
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
            `127.0.0.1:${String(port)} is in use; set LOREBAY_E2E_PORT to the first of eight free ports`,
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
  // Readiness must see this process's markers even when a rename reuses a slug.
  const fd = openSync(log, "w");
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

function daemonReady(log: string, at: Addresses): boolean {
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
  /** Holds the config, the logs, the data directory and the PIDs file. */
  readonly folder: string;
  readonly at: Addresses;
  readonly org: { readonly slug: string; readonly name: string };
  /** The users file the daemon applies at each start. */
  readonly users: string;
  readonly databaseUrl: string;
}

/** A started `lorebayd` with its own `@lorebay/app`. */
export interface Server {
  readonly web: string;
  /** Restarts the daemon with its org's slug set to `slug`; the app, the database and every sign-in stay. */
  renameOrg(slug: string): Promise<void>;
  /** Stops both processes, waits until they exit, and removes the PIDs file. */
  stop(): Promise<void>;
}

const pidsFile = "pids.json";

function serverConfig(
  options: ServerOptions,
  org: ServerOptions["org"],
  hashKey: string,
) {
  return {
    database_url: options.databaseUrl,
    data_directory: join(options.folder, "data"),
    users_file: options.users,
    listen_address: options.at.listen,
    internal_listen_address: options.at.internal,
    render_listen_address: options.at.render,
    web_process_url: `http://${options.at.webProcess}`,
    bases: { web: options.at.web },
    org,
    telemetry: { log_format: "json" },
    identity: {
      hash_key: hashKey,
      // Every journey signs its people in from one address.
      registration_rate_limit: 1000,
      device_rate_limit: 1000,
      device_verification_rate_limit: 1000,
      device_poll_interval_seconds: 1,
    },
  };
}

/** Starts `lorebayd`, then `@lorebay/app` in front of it; stops both when either fails to start. */
export async function startServer(options: ServerOptions): Promise<Server> {
  const { folder, at } = options;
  const { lorebayd, app } = builds();
  const env = withoutServerVariables();
  const config = join(folder, "lorebayd.json");
  // A restart that keeps the hash key keeps every session and sign-in the server issued.
  const hashKey = randomBytes(32).toString("hex");
  const children: ServerProcess[] = [];
  const pidsPath = join(folder, pidsFile);
  const pendingPidsPath = `${pidsPath}.next`;
  let pidsWrite = Promise.resolve();
  let stopping = false;
  const writeConfig = (org: ServerOptions["org"]) =>
    writeFile(config, JSON.stringify(serverConfig(options, org, hashKey)), {
      mode: 0o600,
    });
  // A worker can die during a write, so teardown reads only complete snapshots.
  const recordPids = () => {
    pidsWrite = pidsWrite
      .catch(() => undefined)
      .then(async () => {
        const pids = children
          .filter((server) => !server.isClosed)
          .flatMap(({ child }) => (child.pid === undefined ? [] : [child.pid]));
        await writeFile(pendingPidsPath, JSON.stringify(pids));
        await rename(pendingPidsPath, pidsPath);
      });
    return pidsWrite;
  };
  const track = (server: ServerProcess) => {
    children.push(server);
    void server.closed
      .then(() => (stopping ? undefined : recordPids()))
      .catch(() => undefined);
    return recordPids();
  };
  const startDaemon = async (log: string): Promise<ServerProcess> => {
    const daemon = start(log, lorebayd, ["--config", config], env, folder);
    await track(daemon);
    await waitForStartup(
      daemon,
      `${at.web}/readyz`,
      (text) => daemonReady(text, at),
      (status) => status === 200,
    );
    return daemon;
  };
  const stopAll = async () => {
    stopping = true;
    await Promise.all(children.map(stop));
    await pidsWrite.catch(() => undefined);
    await Promise.all(
      [pidsPath, pendingPidsPath].map((path) => rm(path, { force: true })),
    );
  };

  let daemon: ServerProcess;
  try {
    await mkdir(join(folder, "data"), { recursive: true });
    await writeConfig(options.org);
    daemon = await startDaemon("lorebayd");
    const web = start(
      "web",
      process.execPath,
      [join(app, ".next", "standalone", "apps", "app", "server.js")],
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
    await track(web);
    await waitForStartup(
      web,
      `http://${at.webProcess}/`,
      webReady,
      (status) => status < 500,
      daemon,
    );
  } catch (error) {
    await stopAll().catch(() => undefined);
    throw error;
  }
  return {
    web: at.web,
    async renameOrg(slug) {
      await stop(daemon);
      await writeConfig({ ...options.org, slug });
      daemon = await startDaemon(`lorebayd-${slug}`);
    },
    stop: stopAll,
  };
}

function signal(pid: number, name: NodeJS.Signals | 0): boolean {
  try {
    process.kill(pid, name);
    return true;
  } catch {
    return false;
  }
}

async function stopProcess(pid: number): Promise<void> {
  if (!signal(pid, "SIGTERM")) return;
  const deadline = Date.now() + 15_000;
  while (signal(pid, 0)) {
    if (Date.now() > deadline) {
      signal(pid, "SIGKILL");
      return;
    }
    await sleep(250);
  }
}

/** Stops the processes the PIDs files under `folder/servers` name, which a worker that died outright left running. */
export async function stopLeftovers(folder: string): Promise<void> {
  const servers = join(folder, "servers");
  const blocks = await readdir(servers).catch(() => [] as string[]);
  const pids = await Promise.all(
    blocks.map(async (block) => {
      const text = await readFile(join(servers, block, pidsFile), "utf8").catch(
        () => "[]",
      );
      return JSON.parse(text) as number[];
    }),
  );
  await Promise.all(pids.flat().map(stopProcess));
}
