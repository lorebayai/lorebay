import { createHash, X509Certificate } from "node:crypto";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { getCACertificates, setDefaultCACertificates } from "node:tls";

import {
  test as base,
  expect,
  type BrowserContext,
  type BrowserContextOptions,
  type Page,
} from "@playwright/test";
import { discoverySchema, type Discovery } from "@lorebay/web/api";

import { listedCapabilities, type Capability } from "./capabilities";
import { at } from "./address";
import { cliFor, logIn, type Cli, type CliSetup } from "./cli";
import { connectTool, type Agent } from "./mcp";
import { CliCodePage } from "./pages/cli-code";
import type { PostingChoice } from "./pages/consent";
import { SignInPage } from "./pages/sign-in";
import { loginOf, type Org, type Person, type Target } from "./target";

export { expect };

/** The option each project of a journey config sets. */
export interface TargetOptions {
  target: Target;
}

/** A person signed in through the product: a page with their browser state, and their CLI, which signs in on its first command. */
export interface Session {
  readonly page: Page;
  readonly cli: Cli;
}

type StorageState = Awaited<ReturnType<BrowserContext["storageState"]>>;

interface SignIns {
  readonly folder: string;
  /** Each person's browser state. */
  readonly people: Map<string, Promise<StorageState>>;
  /** Each person's CLI home, signed in on its first command. */
  readonly clis: Map<string, Promise<string>>;
}

interface WorkerFixtures {
  discovery: Discovery;
  listed: ReadonlySet<string>;
  signIns: SignIns;
  /** Stops what the target started for this worker once the worker ends. */
  targetCleanup: undefined;
}

interface TestFixtures {
  /** Signs the person in once per worker, then opens a page with their browser state; their CLI signs in on its first command. */
  signIn: (org: Org, person: Person) => Promise<Session>;
  /** Connects a tool named `tool` for the person through the consent page. */
  connect: (
    org: Org,
    person: Person,
    tool: string,
    posting?: PostingChoice,
  ) => Promise<Agent>;
  /** Opens a browser context the test watches the console of and closes, from `storageState` when given. */
  openContext: (
    storageState?: StorageState,
    options?: BrowserContextOptions,
  ) => Promise<BrowserContext>;
  /** Content-security-policy violations and missing messages the browser contexts logged; the test fails on any. */
  consoleFailures: string[];
  expectedListed: undefined;
}

let listedInWorker: ReadonlySet<string> | undefined;

/** Whether discovery lists `capability`; when it doesn't, records the absent branch the journey takes. */
export function needs(capability: Capability): boolean {
  if (!listedInWorker) {
    throw new Error(
      "test.needs runs inside a test, after the worker reads discovery",
    );
  }
  if (listedInWorker.has(capability)) return true;
  base.info().annotations.push({ type: "absent", description: capability });
  return false;
}

/** The CLI under test with `home` as its home folder, trusting the target's authority. */
export function cliSetup(target: Target, home: string): CliSetup {
  return {
    executable: target.cli,
    home,
    certificateFile: target.authority.certificateFile,
  };
}

type OpenContext = TestFixtures["openContext"];

// Playwright surfaces Chromium's content-security-policy reports only as console messages.
function watchConsole(context: BrowserContext, failures: string[]): void {
  context.on("console", (message) => {
    const text = message.text();
    if (/content security policy|MISSING_MESSAGE/i.test(text))
      failures.push(text);
  });
}

async function browserSignIn(
  openContext: OpenContext,
  web: string,
  person: Person,
): Promise<StorageState> {
  const context = await openContext();
  const page = await context.newPage();
  await new SignInPage(page, web).signIn(loginOf(person), person.password);
  const storageState = await context.storageState();
  await context.close();
  return storageState;
}

async function cliSignIn(
  openContext: OpenContext,
  web: string,
  target: Target,
  org: Org,
  storageState: StorageState,
  home: string,
): Promise<string> {
  const context = await openContext(storageState);
  const codePage = await context.newPage();
  await logIn(cliSetup(target, home), web, (code) =>
    new CliCodePage(codePage, web).confirm(code, org.name),
  );
  await context.close();
  return home;
}

// The CLI signs in only when a journey first runs it, so a journey that uses only the browser needs no CLI sign-in.
function lazyCli(target: Target, home: () => Promise<string>): Cli {
  return {
    async run(...args) {
      return cliFor(cliSetup(target, await home())).run(...args);
    },
    async runPlain(...args) {
      return cliFor(cliSetup(target, await home())).runPlain(...args);
    },
    async spawnWithBrowser(...args) {
      return cliFor(cliSetup(target, await home())).spawnWithBrowser(...args);
    },
    async accessToken() {
      return cliFor(cliSetup(target, await home())).accessToken();
    },
  };
}

async function readDiscovery(address: string): Promise<Discovery> {
  const response = await fetch(new URL("/v1/discovery", address));
  if (!response.ok) {
    throw new Error(
      `Discovery at ${address} answered HTTP ${String(response.status)}`,
    );
  }
  return discoverySchema.parse(await response.json());
}

const extended = base.extend<TestFixtures, TargetOptions & WorkerFixtures>({
  target: [
    () => {
      throw new Error(
        "Set the project's target in its config, as coreConfig does",
      );
    },
    { scope: "worker", option: true },
  ],
  targetCleanup: [
    async ({ target }, use) => {
      await use(undefined);
      await target.close?.();
    },
    { scope: "worker", auto: true },
  ],
  launchOptions: [
    async ({ launchOptions, target }, use) => {
      const { certificateFile } = target.authority;
      if (!certificateFile) {
        await use(launchOptions);
        return;
      }
      const certificate = new X509Certificate(await readFile(certificateFile));
      const key = certificate.publicKey.export({ type: "spki", format: "der" });
      const hash = createHash("sha256").update(key).digest("base64");
      // Chromium can't add a root; this accepts only chains that carry the authority's key.
      await use({
        ...launchOptions,
        args: [
          ...(launchOptions.args ?? []),
          `--ignore-certificate-errors-spki-list=${hash}`,
        ],
      });
    },
    { scope: "worker" },
  ],
  discovery: [
    async ({ target }, use) => {
      const { certificateFile } = target.authority;
      if (certificateFile) {
        const certificate = await readFile(certificateFile, "utf8");
        setDefaultCACertificates([
          ...getCACertificates("default"),
          certificate,
        ]);
      }
      const address =
        typeof target.bases === "string" ? target.bases : target.bases.web;
      await use(await readDiscovery(address));
    },
    { scope: "worker" },
  ],
  listed: [
    async ({ discovery }, use) => {
      listedInWorker = listedCapabilities(discovery);
      await use(listedInWorker);
    },
    { scope: "worker", auto: true },
  ],
  signIns: [
    async ({}, use) => {
      const folder = await mkdtemp(join(tmpdir(), "lorebay-e2e-"));
      try {
        await use({ folder, people: new Map(), clis: new Map() });
      } finally {
        await rm(folder, { recursive: true, force: true });
      }
    },
    { scope: "worker" },
  ],
  expectedListed: [
    async ({ target, listed }, use, testInfo) => {
      for (const capability of target.expected) {
        if (!listed.has(capability)) {
          testInfo.annotations.push({
            type: "missing",
            description: capability,
          });
        }
      }
      await use(undefined);
    },
    { auto: true },
  ],
  consoleFailures: [
    async ({ context }, use) => {
      const failures: string[] = [];
      watchConsole(context, failures);
      await use(failures);
      expect(failures).toEqual([]);
    },
    { auto: true },
  ],
  openContext: async ({ browser, consoleFailures }, use) => {
    const contexts: BrowserContext[] = [];
    await use(async (storageState, options) => {
      const context = await browser.newContext({
        ...options,
        ...(storageState && { storageState }),
      });
      watchConsole(context, consoleFailures);
      contexts.push(context);
      return context;
    });
    await Promise.all(contexts.map((context) => context.close()));
  },
  signIn: async ({ discovery, target, signIns, openContext }, use) => {
    await use(async (org, person) => {
      const web = org.web ?? discovery.bases.web;
      const key = `${web} ${person.username}`;
      let signedIn = signIns.people.get(key);
      if (!signedIn) {
        signedIn = browserSignIn(openContext, web, person);
        signIns.people.set(key, signedIn);
      }
      const storageState = await signedIn;
      const home = () => {
        let cli = signIns.clis.get(key);
        if (!cli) {
          cli = mkdtemp(join(signIns.folder, "home-")).then((folder) =>
            cliSignIn(openContext, web, target, org, storageState, folder),
          );
          signIns.clis.set(key, cli);
        }
        return cli;
      };
      const context = await openContext(storageState);
      return { page: await context.newPage(), cli: lazyCli(target, home) };
    });
  },
  connect: async ({ signIn, discovery }, use) => {
    await use(async (org, person, tool, posting) => {
      const { page, cli } = await signIn(org, person);
      const bases = org.web
        ? (await readDiscovery(org.web)).bases
        : discovery.bases;
      const token = await cli.accessToken();
      const response = await fetch(
        at(bases.api, `v1/namespaces/${encodeURIComponent(org.slug)}`),
        { headers: { authorization: `Bearer ${token}` } },
      );
      if (!response.ok) {
        throw new Error(
          `Namespace ${org.slug} answered HTTP ${String(response.status)}`,
        );
      }
      const namespace = (await response.json()) as { readonly id: string };
      return connectTool(page, bases, org.slug, namespace.id, tool, posting);
    });
  },
});

/** Playwright's `test` with this suite's fixtures, and `test.needs` to pick a journey's branch. */
export const test = Object.assign(extended, { needs });
