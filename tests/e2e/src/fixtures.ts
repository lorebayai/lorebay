import { createHash, X509Certificate } from "node:crypto";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { getCACertificates, setDefaultCACertificates } from "node:tls";

import {
  test as base,
  expect,
  type Browser,
  type BrowserContext,
  type Page,
} from "@playwright/test";
import { discoverySchema, type Discovery } from "@lorebay/web/api";

import { at } from "./address";
import { listedCapabilities, type Capability } from "./capabilities";
import { cliFor, logIn, type Cli, type CliSetup } from "./cli";
import { connectTool, type Agent } from "./mcp";
import type { Org, Person, Target } from "./target";

export { expect };

/** The option each project of a journey config sets. */
export interface TargetOptions {
  target: Target;
}

/** A person signed in through the product: a page with their browser state, and their CLI. */
export interface Session {
  readonly page: Page;
  readonly cli: Cli;
}

type StorageState = Awaited<ReturnType<BrowserContext["storageState"]>>;

interface SignedIn {
  readonly storageState: StorageState;
  readonly home: string;
}

interface SignIns {
  readonly folder: string;
  readonly people: Map<string, Promise<SignedIn>>;
}

interface WorkerFixtures {
  discovery: Discovery;
  listed: ReadonlySet<string>;
  signIns: SignIns;
}

interface TestFixtures {
  /** Signs the person in once per worker, then opens a page with their browser state. */
  signIn: (org: Org, person: Person) => Promise<Session>;
  /** Connects a tool named `tool` for the person through the consent page. */
  connect: (org: Org, person: Person, tool: string) => Promise<Agent>;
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

function cliSetup(target: Target, home: string): CliSetup {
  return {
    executable: target.cli,
    home,
    certificateFile: target.authority.certificateFile,
  };
}

async function signInOnce(
  browser: Browser,
  web: string,
  target: Target,
  org: Org,
  person: Person,
  home: string,
): Promise<SignedIn> {
  const context = await browser.newContext();
  try {
    const page = await context.newPage();
    await page.goto(at(web, "sign-in").href);
    await page
      .getByLabel("Username or email", { exact: true })
      .fill(person.username);
    await page.getByLabel("Password", { exact: true }).fill(person.password);
    await page.getByRole("button", { name: "Sign in", exact: true }).click();
    await page.waitForURL((url) => !url.pathname.endsWith("/sign-in"));

    await logIn(cliSetup(target, home), web, async (code) => {
      await page.goto(
        at(web, `sign-in/code?${new URLSearchParams({ code }).toString()}`)
          .href,
      );
      const confirm = page.getByRole("button", {
        name: "Confirm",
        exact: true,
      });
      await expect(confirm).toBeVisible();
      // Until hydration the page offers a native select; the radio group replaces it.
      await expect(
        page.getByRole("combobox", { name: "Works in" }),
      ).toBeHidden();
      const worksIn = page.getByRole("radiogroup", { name: "Works in" });
      if (await worksIn.isVisible()) {
        await worksIn
          .getByRole("radio", { name: org.name, exact: true })
          .check();
      }
      await confirm.click();
      await expect(
        page.getByText(
          /^The Lorebay CLI on .+ is signed in\. You can close this\.$/,
        ),
      ).toBeVisible();
    });
    return { storageState: await context.storageState(), home };
  } finally {
    await context.close();
  }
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
      const response = await fetch(new URL("/v1/discovery", address));
      if (!response.ok) {
        throw new Error(
          `Discovery at ${address} answered HTTP ${String(response.status)}`,
        );
      }
      await use(discoverySchema.parse(await response.json()));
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
        await use({ folder, people: new Map() });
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
  signIn: async ({ browser, discovery, target, signIns }, use) => {
    const contexts: BrowserContext[] = [];
    await use(async (org, person) => {
      const key = `${org.slug}/${person.username}`;
      let signedIn = signIns.people.get(key);
      if (!signedIn) {
        signedIn = mkdtemp(join(signIns.folder, "home-")).then((home) =>
          signInOnce(browser, discovery.bases.web, target, org, person, home),
        );
        signIns.people.set(key, signedIn);
      }
      const { storageState, home } = await signedIn;
      const context = await browser.newContext({ storageState });
      contexts.push(context);
      return {
        page: await context.newPage(),
        cli: cliFor(cliSetup(target, home)),
      };
    });
    await Promise.all(contexts.map((context) => context.close()));
  },
  connect: async ({ signIn, discovery }, use) => {
    await use(async (org, person, tool) => {
      const { page } = await signIn(org, person);
      return connectTool(page, discovery.bases, org.slug, tool);
    });
  },
});

/** Playwright's `test` with this suite's fixtures, and `test.needs` to pick a journey's branch. */
export const test = Object.assign(extended, { needs });
