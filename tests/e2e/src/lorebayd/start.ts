import { execFileSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { cp, mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import {
  addresses,
  builds,
  requireFreePort,
  serverAdmin,
  startServer,
  type Server,
} from "./server";
import {
  dbAccountsDatabaseVariable,
  dbAccountsFile,
  folderVariable,
  org,
  poolSize,
  setupInitialAdminPassword,
  type Pool,
  type SharedDbAccounts,
} from "./target";

function hashPassword(lorebayd: string, password: string): string {
  return execFileSync(lorebayd, ["hash-password"], {
    input: password,
    encoding: "utf8",
  }).trim();
}

async function writeUsers(
  folder: string,
  lorebayd: string,
): Promise<{ users: string; password: string }> {
  const password = randomBytes(24).toString("base64url");
  const usernames = Array.from(
    { length: poolSize },
    (_, index) => `person-${String(index + 1)}`,
  );
  // Every hash in a users file must share Argon2 parameters, so one hash serves the whole pool.
  const passwordHash = hashPassword(lorebayd, password);
  const users = join(folder, "users.json");
  // The Server admin stays out of the pool, so no journey signs in as an admin it didn't ask for.
  await writeFile(
    users,
    JSON.stringify(
      [...usernames, serverAdmin].map((username) => ({
        username,
        password_hash: passwordHash,
      })),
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
  return { users, password };
}

export interface StartOptions {
  readonly previewBase?: (port: number) => string;
}

/** Starts `lorebayd` and `@lorebay/app` on loopback for one run, and returns their teardown. */
export async function startLorebaydWith(
  options?: StartOptions,
): Promise<() => Promise<void>> {
  const at = addresses();
  const { lorebayd, app } = builds();
  const folder = await mkdtemp(join(tmpdir(), "lorebay-journeys-"));
  let server: Server | undefined;
  let dbAccountsServer: Server | undefined;
  const teardown = async () => {
    await dbAccountsServer?.stop();
    await server?.stop();
    await rm(folder, { recursive: true, force: true });
  };
  try {
    // Another run on these ports would receive this run's credentials; own-org and db-accounts servers take blocks 1 and 2.
    for (const port of [
      ...at.ports,
      ...addresses(1).ports,
      ...addresses(2).ports,
    ]) {
      await requireFreePort(port);
    }
    const { users, password } = await writeUsers(folder, lorebayd);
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

    server = await startServer({
      folder,
      at,
      org,
      users,
      // An empty value, as a CI matrix sets for SQLite, picks SQLite too.
      databaseUrl:
        process.env.DATABASE_URL || `sqlite:${join(folder, "lorebay.sqlite3")}`,
      ...(options?.previewBase && {
        previewBase: options.previewBase(at.ports[0]),
      }),
    });
    const dbAccountsUrl = process.env[dbAccountsDatabaseVariable];
    if (process.env.DATABASE_URL?.startsWith("postgres") && dbAccountsUrl) {
      const dbFolder = join(folder, "servers", "db-accounts");
      await mkdir(dbFolder, { recursive: true });
      const dbAt = addresses(2);
      const dbOrg = { slug: "db-accounts", name: "Database Accounts" };
      dbAccountsServer = await startServer({
        folder: dbFolder,
        at: dbAt,
        org: dbOrg,
        databaseUrl: dbAccountsUrl,
      });
      if (!dbAccountsServer.setupLinkCode) {
        throw new Error("Database-accounts server printed no setup link code");
      }
      await setupInitialAdminPassword(
        dbAt,
        dbAccountsServer.setupLinkCode,
        password,
      );
      const shared: SharedDbAccounts = {
        org: {
          ...dbOrg,
          web: dbAccountsServer.web,
          people: [{ username: serverAdmin, password }],
        },
        at: dbAt,
      };
      await writeFile(join(folder, dbAccountsFile), JSON.stringify(shared), {
        mode: 0o600,
      });
    }
    process.env[folderVariable] = folder;
    return teardown;
  } catch (error) {
    await teardown().catch(() => undefined);
    throw error;
  }
}

export default function startLorebayd(): Promise<() => Promise<void>> {
  return startLorebaydWith();
}
