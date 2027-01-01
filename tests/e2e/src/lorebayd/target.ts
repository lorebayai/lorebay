import { mkdir, readFile } from "node:fs/promises";
import { join } from "node:path";

import type { Org, OrgOptions, Person, Target } from "../target";

import {
  addresses,
  builds,
  journeyTimers,
  localeFixture,
  requireFreePort,
  serverAdmin,
  startServerUntilClose,
  type Addresses,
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
export const dbAccountsDatabaseVariable =
  "LOREBAY_E2E_DB_ACCOUNTS_DATABASE_URL";
/** The file holding the shared Postgres database-accounts server started by global setup. */
export const dbAccountsFile = "db-accounts.json";

export interface SharedDbAccounts {
  readonly org: Org;
  readonly at: Addresses;
}

async function readSharedDbAccounts(): Promise<SharedDbAccounts | undefined> {
  try {
    return JSON.parse(
      await readFile(join(runFolder(), dbAccountsFile), "utf8"),
    ) as SharedDbAccounts;
  } catch (error) {
    if (error instanceof Error && "code" in error && error.code === "ENOENT") {
      return undefined;
    }
    throw error;
  }
}

export async function setupInitialAdminPassword(
  at: Addresses,
  code: string,
  password: string,
): Promise<void> {
  const now = Date.now();
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[0] = Math.floor(now / 2 ** 40) & 0xff;
  bytes[1] = Math.floor(now / 2 ** 32) & 0xff;
  bytes[2] = Math.floor(now / 2 ** 24) & 0xff;
  bytes[3] = Math.floor(now / 2 ** 16) & 0xff;
  bytes[4] = Math.floor(now / 2 ** 8) & 0xff;
  bytes[5] = now & 0xff;
  bytes[6] = ((bytes[6] ?? 0) & 0x0f) | 0x70;
  bytes[8] = ((bytes[8] ?? 0) & 0x3f) | 0x80;
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join(
    "",
  );
  const idempotencyKey = `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
  const response = await fetch(`http://${at.internal}/v1/me/password`, {
    method: "PATCH",
    headers: {
      "Content-Type": "application/json",
      "Idempotency-Key": idempotencyKey,
      "Lorebay-Device": "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
    },
    body: JSON.stringify({ code, password }),
  });
  if (!response.ok) {
    throw new Error(
      `Failed to set initial database account password: ${String(response.status)} ${await response.text()}`,
    );
  }
}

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
async function ownDatabaseUrl(
  folder: string,
  serverFolder: string,
  databaseAccounts = false,
): Promise<string> {
  if (!process.env.DATABASE_URL?.startsWith("postgres")) {
    return `sqlite:${join(serverFolder, "lorebay.sqlite3")}`;
  }
  const variable = databaseAccounts
    ? dbAccountsDatabaseVariable
    : ownDatabaseVariable;
  const marker = databaseAccounts ? "postgres-db-accounts" : "postgres-own";
  const url = process.env[variable];
  if (!url) {
    throw new Error(
      `Set ${variable} to an empty database on DATABASE_URL's server`,
    );
  }
  try {
    await mkdir(join(folder, "servers", marker));
  } catch (error) {
    if (taken(error)) {
      throw new Error(`${variable} holds one org of its own per run`);
    }
    throw error;
  }
  return url;
}

async function orgOfItsOwn(
  count: number,
  databaseAccounts = false,
): Promise<Org> {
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
      ...(databaseAccounts ? {} : { users: join(folder, "users.json") }),
      databaseUrl: await ownDatabaseUrl(folder, serverFolder, databaseAccounts),
    },
    ownShutdown.signal,
  );
  ownServers.set(server.web, server);
  if (databaseAccounts) {
    const code = server.setupLinkCode;
    if (!code) {
      throw new Error("Database-accounts server printed no setup link code");
    }
    await setupInitialAdminPassword(at, code, pool.password);
    return {
      ...own,
      web: server.web,
      people: [{ username: serverAdmin, password: pool.password }],
    };
  }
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
    ...(process.env.LOREBAY_E2E_ACHIEVEMENT_REQUESTS === "false"
      ? ([] as const)
      : (["surface.achievement_requests"] as const)),
    "surface.step_up",
    "sign_in_methods.password",
    "sign_in_methods.device_code",
    "account.password",
  ],
  facts: { timers: journeyTimers, offersLanguageChoice: localeFixture },
  async makeOrg(people: number, options?: OrgOptions): Promise<Org> {
    if (options?.databaseAccounts) {
      const shared = await readSharedDbAccounts();
      if (shared) return shared.org;
    }
    if (options?.own || options?.databaseAccounts) {
      return ownOperation(() =>
        orgOfItsOwn(people, options.databaseAccounts === true),
      );
    }
    return { ...org, people: await freshPeople(people) };
  },
  async webAdapters(given: Org) {
    if (given.web === undefined) return webAdapters(given, addresses());
    const server = ownServers.get(given.web);
    if (server) return webAdapters(given, server.at);
    const shared = await readSharedDbAccounts();
    if (shared?.org.web === given.web) return webAdapters(given, shared.at);
    throw new Error("The target did not start this org's server");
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
