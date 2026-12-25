import { mkdir, readFile } from "node:fs/promises";
import { join } from "node:path";

import type { Org, OrgOptions, Person, Target } from "../target";

import {
  addresses,
  builds,
  journeyTimers,
  requireFreePort,
  startServerUntilClose,
  type Server,
} from "./server";
import { webAdapters } from "./web-adapters";

/** The bootstrap org every journey on this target works in. */
export const org = { slug: "journeys", name: "Journeys" } as const;

/** People in the users file; each journey takes fresh ones. */
export const poolSize = 128;

/** The variable naming the run's folder, which the global setup writes and workers read. */
export const folderVariable = "LOREBAY_E2E_FOLDER";

/** What the global setup leaves in the run's folder for `makeOrg`. */
export interface Pool {
  readonly password: string;
  readonly usernames: readonly string[];
}

/** The variable naming the empty Postgres database an org of its own runs on, beside the run's own. */
const ownDatabaseVariable = "LOREBAY_E2E_OWN_DATABASE_URL";

function runFolder(): string {
  const folder = process.env[folderVariable];
  if (!folder) {
    throw new Error(
      "Run the journeys with playwright.config.ts, whose global setup starts lorebayd",
    );
  }
  return folder;
}

function taken(error: unknown): boolean {
  return error instanceof Error && "code" in error && error.code === "EEXIST";
}

// Workers are separate processes, so a person is claimed by creating their folder.
async function claim(folder: string, username: string): Promise<boolean> {
  try {
    await mkdir(join(folder, "claims", username));
    return true;
  } catch (error) {
    if (taken(error)) return false;
    throw error;
  }
}

async function readPool(folder: string): Promise<Pool> {
  return JSON.parse(await readFile(join(folder, "pool.json"), "utf8")) as Pool;
}

async function freshPeople(count: number): Promise<Person[]> {
  const folder = runFolder();
  const pool = await readPool(folder);
  const people: Person[] = [];
  for (const username of pool.usernames) {
    if (people.length === count) break;
    if (await claim(folder, username)) {
      people.push({ username, password: pool.password });
    }
  }
  if (people.length < count) {
    throw new Error(
      `The users file has fewer than ${String(count)} unclaimed people; raise poolSize`,
    );
  }
  return people;
}

const ownServers = new Map<string, Server>();
const ownOperations = new Set<Promise<unknown>>();
const ownShutdown = new AbortController();
let ownClose: Promise<void> | undefined;

async function ownOperation<T>(run: () => Promise<T>): Promise<T> {
  // Playwright can start worker teardown before the test callback has settled.
  const operation = Promise.resolve().then(() => {
    ownShutdown.signal.throwIfAborted();
    return run();
  });
  ownOperations.add(operation);
  try {
    return await operation;
  } finally {
    ownOperations.delete(operation);
  }
}

async function closeOwnServers(): Promise<void> {
  ownShutdown.abort(new Error("The journey target is closing"));
  await Promise.allSettled(ownOperations);
  await Promise.all([...ownServers.values()].map((server) => server.stop()));
  ownServers.clear();
}

// Workers are separate processes, so a server's ports are claimed by creating its folder.
async function claimServer(
  folder: string,
): Promise<{ block: number; serverFolder: string }> {
  await mkdir(join(folder, "servers"), { recursive: true });
  for (let block = 1; ; block += 1) {
    const serverFolder = join(folder, "servers", String(block));
    try {
      await mkdir(serverFolder);
      return { block, serverFolder };
    } catch (error) {
      if (!taken(error)) throw error;
    }
  }
}

// An org of its own runs on the run's kind of database, so the Postgres run renames on Postgres.
// A step-up server always uses SQLite so it never claims the single Postgres own-org database.
async function ownDatabaseUrl(
  folder: string,
  serverFolder: string,
  stepUp: boolean,
): Promise<string> {
  if (stepUp || !process.env.DATABASE_URL?.startsWith("postgres")) {
    return `sqlite:${join(serverFolder, "lorebay.sqlite3")}`;
  }
  const url = process.env[ownDatabaseVariable];
  if (!url) {
    throw new Error(
      `Set ${ownDatabaseVariable} to an empty database on DATABASE_URL's server`,
    );
  }
  try {
    await mkdir(join(folder, "servers", "postgres-own"));
  } catch (error) {
    if (taken(error)) {
      throw new Error(
        `${ownDatabaseVariable} holds one org of its own per run`,
      );
    }
    throw error;
  }
  return url;
}

async function orgOfItsOwn(count: number, stepUp = false): Promise<Org> {
  const folder = runFolder();
  const pool = await readPool(folder);
  if (count > pool.usernames.length) {
    throw new Error(
      `The users file has fewer than ${String(count)} people; raise poolSize`,
    );
  }
  const { block, serverFolder } = await claimServer(folder);
  const at = addresses(block);
  for (const port of at.ports) await requireFreePort(port);
  const own = { slug: `team-${String(block)}`, name: `Team ${String(block)}` };
  const server = await startServerUntilClose(
    {
      folder: serverFolder,
      at,
      org: own,
      users: join(folder, "users.json"),
      databaseUrl: await ownDatabaseUrl(folder, serverFolder, stepUp),
      stepUp,
    },
    ownShutdown.signal,
  );
  ownServers.set(server.web, server);
  return {
    ...own,
    web: server.web,
    people: pool.usernames
      .slice(0, count)
      .map((username) => ({ username, password: pool.password })),
  };
}

/** `lorebayd` with `@lorebay/app`, as the global setup starts them from this checkout's builds. */
export const lorebayd: Target = {
  bases: addresses().web,
  cli: builds().lorebay,
  authority: {},
  expected: [
    "surface.web_api",
    "surface.mcp",
    "surface.oauth",
    "surface.uploads",
    "surface.cli_sign_in",
    "surface.sign_in",
    "surface.api_reference",
    "surface.profile",
    "surface.notifications",
    "surface.unsubscribe",
    "surface.audit_log",
    "surface.space_pages",
    "surface.live_view",
    "surface.live",
    "surface.presence",
    "surface.focused_view",
    "surface.inbox",
    "surface.files_page",
    "surface.space_settings",
    "surface.achievement_requests",
    "sign_in_methods.password",
    "sign_in_methods.device_code",
    "account.password",
  ],
  facts: { timers: journeyTimers },
  async makeOrg(people: number, options?: OrgOptions): Promise<Org> {
    if (options?.own || options?.stepUp) {
      return ownOperation(() => orgOfItsOwn(people, Boolean(options.stepUp)));
    }
    return { ...org, people: await freshPeople(people) };
  },
  webAdapters(given: Org) {
    if (given.web === undefined) return webAdapters(given, addresses());
    const server = ownServers.get(given.web);
    if (!server) throw new Error("The target did not start this org's server");
    return webAdapters(given, server.at);
  },
  async renameOrg(given: Org, slug: string): Promise<Org> {
    return ownOperation(async () => {
      const server =
        given.web === undefined ? undefined : ownServers.get(given.web);
      if (!server) {
        throw new Error("renameOrg renames only an org makeOrg gave with own");
      }
      await server.renameOrg(slug);
      return { ...given, slug };
    });
  },
  close(): Promise<void> {
    return (ownClose ??= closeOwnServers());
  },
};
