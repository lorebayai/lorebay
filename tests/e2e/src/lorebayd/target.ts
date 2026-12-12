import { mkdir, readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import type { Org, Person, Target } from "../target";

/** The bootstrap org every journey on this target works in. */
export const org = { slug: "journeys", name: "Journeys" } as const;

/** People in the users file; each journey takes fresh ones, a retry too. */
export const poolSize = 48;

/** The variable naming the run's folder, which the global setup writes and workers read. */
export const folderVariable = "LOREBAY_E2E_FOLDER";

/** What the global setup leaves in the run's folder for `makeOrg`. */
export interface Pool {
  readonly password: string;
  readonly usernames: readonly string[];
}

const root = fileURLToPath(new URL("../../../../", import.meta.url));

/** Four loopback ports from `LOREBAY_E2E_PORT`: public, internal, render and the web process. */
export function addresses() {
  const first = Number(process.env.LOREBAY_E2E_PORT ?? "47180");
  if (!Number.isInteger(first) || first < 1024 || first > 65532) {
    throw new Error("LOREBAY_E2E_PORT must be a port from 1024 to 65532");
  }
  const at = (offset: number) => `127.0.0.1:${String(first + offset)}`;
  return {
    web: `http://${at(0)}`,
    listen: at(0),
    internal: at(1),
    render: at(2),
    webProcess: at(3),
    webProcessPort: first + 3,
  };
}

/** The builds `moon run tests/e2e:journeys` makes first. */
export function builds() {
  const target = resolve(root, process.env.CARGO_TARGET_DIR ?? "target");
  return {
    lorebayd: join(target, "debug", "lorebayd"),
    lorebay: join(target, "debug", "lorebay"),
    app: join(root, "apps", "app"),
  };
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

// Workers are separate processes, so a person is claimed by creating their folder, which only one worker can.
async function claim(folder: string, username: string): Promise<boolean> {
  try {
    await mkdir(join(folder, "claims", username));
    return true;
  } catch (error) {
    if (taken(error)) return false;
    throw error;
  }
}

async function freshPeople(count: number): Promise<Person[]> {
  const folder = runFolder();
  const pool = JSON.parse(
    await readFile(join(folder, "pool.json"), "utf8"),
  ) as Pool;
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
    "sign_in_methods.password",
    "sign_in_methods.device_code",
    "account.password",
  ],
  facts: {},
  async makeOrg(people): Promise<Org> {
    return { ...org, people: await freshPeople(people) };
  },
};
