import { getNamespace } from "@lorebay/web/api";
import { randomUUID } from "node:crypto";

import { expect, type Page } from "@playwright/test";
import {
  discoverySchema,
  listNamespaces,
  type Discovery,
} from "@lorebay/web/api";

import { at, sameAddress } from "./address";
import { newIdempotencyKey } from "./idempotency";
import { listedCapabilities, type Capability } from "./capabilities";
import type { CliResult } from "./cli";
import { needs, test, type Session } from "./fixtures";
import type { Agent, ToolResult } from "./mcp";
import { CliCodePage } from "./pages/cli-code";
import { expectGenericPage, expectLinkNotice } from "./pages/notices";
import { Shell } from "./pages/shell";
import { SignInPage } from "./pages/sign-in";
import { loginOf, type Org, type Person } from "./target";

/** The record a successful CLI command printed first. */
// eslint-disable-next-line @typescript-eslint/no-unnecessary-type-parameters -- The caller supplies the CLI record shape.
export function cliRecord<T>(result: CliResult): T {
  expect(result.problem).toBeUndefined();
  expect(result.exitCode).toBe(0);
  const record = result.output[0];
  if (typeof record === "object" && record !== null && "requests" in record) {
    expect(record).toMatchObject({ outcome: "done" });
    const requests = record.requests as readonly unknown[];
    expect(requests).toHaveLength(1);
    return requests[0] as T;
  }
  return record as T;
}

/** Previews a confirmed CLI command with `--yes`, then runs it with its `--confirmation` token. */
export async function confirmCli(
  session: Session,
  ...args: string[]
): Promise<unknown> {
  const preview = await session.cli.run(...args, "--yes");
  expect(preview.exitCode).toBe(2);
  const confirmation = preview.problem?.confirmation;
  expect(typeof confirmation).toBe("string");
  if (typeof confirmation !== "string") {
    throw new Error("expected confirmation token");
  }
  return cliRecord(
    await session.cli.run(...args, "--yes", "--confirmation", confirmation),
  );
}

/** Every item a successful CLI list printed, without its `next` and `count` lines. */
export function cliItems<T>(result: CliResult): T[] {
  expect(result.problem).toBeUndefined();
  expect(result.exitCode).toBe(0);
  return result.output.filter(
    (line) =>
      !(
        typeof line === "object" &&
        line !== null &&
        ("next" in line || Object.keys(line).join() === "count")
      ),
  ) as T[];
}

/** Expects a CLI command to exit with a 4xx problem from the server. */
export function cliRefusal(result: CliResult): void {
  expect(result.exitCode).not.toBe(0);
  const status = result.problem?.status;
  expect(status).toBeGreaterThanOrEqual(400);
  expect(status).toBeLessThan(500);
}

/** The structured content of a tool call that succeeded. */
// eslint-disable-next-line @typescript-eslint/no-unnecessary-type-parameters -- The caller supplies the MCP record shape.
export function toolRecord<T>(result: ToolResult): T {
  expect(result.isError ?? false).toBe(false);
  return result.structuredContent as T;
}

/** Expects the tool's answer to report a refusal. */
export function toolRefusal(result: ToolResult): void {
  expect(result.isError).toBe(true);
}

/** Calls a write tool with a fresh idempotency key, as every write takes one. */
export function toolWrite(
  agent: Agent,
  tool: string,
  args: Record<string, unknown>,
): Promise<ToolResult> {
  return agent.call(tool, { ...args, idempotency_key: randomUUID() });
}

/** Starts a task and plans a child under it with the same agent. */
export async function planChildTask(
  agent: Agent,
  space: Space,
  parentTitle: string,
  childTitle: string,
) {
  const parent = toolRecord<TaskRecord & { short_link: string | null }>(
    await toolWrite(agent, "start_task", {
      space_id: space.id,
      title: parentTitle,
    }),
  );
  const child = toolRecord<{ task_id: string; key: string }>(
    await toolWrite(agent, "create_task", {
      space_id: space.id,
      title: childTitle,
      parent: parent.task_id,
    }),
  );
  return { parent, child };
}

/** Expects the agent's outline read to show these headlines, newest first, and none left out. */
export async function expectAgentOutline(
  agent: Agent,
  task_id: string,
  headlines: readonly string[],
): Promise<void> {
  const { outline } = toolRecord<{
    outline: { items: readonly { headline: string }[]; omitted: number };
  }>(await agent.call("get_task", { task_id, include_outline: true }));
  expect(outline.items.map(({ headline }) => headline)).toEqual(headlines);
  expect(outline.omitted).toBe(0);
}

/** The capabilities a browser sign-in uses: the sign-in page with a password. */
export const browserSignInNeeds = [
  "surface.sign_in",
  "sign_in_methods.password",
] as const;

/** The capabilities the CLI's device sign-in uses, confirmed on the CLI code page. */
export const cliSignInNeeds = [
  "surface.cli_sign_in",
  "sign_in_methods.device_code",
  "surface.oauth",
] as const;

/** The capabilities `signIn` and the CLI it gives use. */
export const signInNeeds = [...browserSignInNeeds, ...cliSignInNeeds] as const;

/** The capabilities `connect` and an agent's tool calls use. */
export const agentNeeds = ["surface.oauth", "surface.mcp"] as const;

function missingNeeds(capabilities: readonly Capability[]): Capability[] {
  return capabilities.filter((capability) => !needs(capability));
}

/** Whether discovery lists every capability; each missing one is recorded as the journey's absent branch. */
export function needsAll(...capabilities: readonly Capability[]): boolean {
  return missingNeeds(capabilities).length === 0;
}

function refusalOrg(org: Org | undefined, capability: Capability): Org {
  if (!org) {
    throw new Error(`needsWithRefusals needs an org to check ${capability}`);
  }
  return org;
}

/** Records every missing need and checks its documented refusal where the target's public surfaces can expose it. */
export async function needsWithRefusals(
  {
    discovery,
    page,
    org,
  }: { readonly discovery: Discovery; readonly page: Page; readonly org?: Org },
  ...capabilities: readonly Capability[]
): Promise<boolean> {
  const missing =
    await test.step("reads gates from discovery capabilities", () =>
      missingNeeds(capabilities));
  if (missing.length === 0) return true;

  const { api, mcp, web } = discovery.bases;
  const anonymous = {
    credentials: "omit",
    redirect: "manual",
  } as const;
  const post = { ...anonymous, method: "POST" };
  if (missing.includes("surface.mcp")) {
    await test.step("the unreleased MCP surface refuses a call", async () => {
      const { slug } = refusalOrg(org, "surface.mcp");
      expect(
        (
          await fetch(
            at(mcp, `${slug}/00000000-0000-0000-0000-000000000000`),
            post,
          )
        ).status,
      ).toBe(501);
    });
  }
  if (missing.includes("surface.web_api")) {
    await test.step("the unreleased Web API refuses a space write", async () => {
      const { slug } = refusalOrg(org, "surface.web_api");
      const response = await fetch(
        at(api, `v1/namespaces/${slug}/spaces`),
        post,
      );
      expect(response.status).toBe(501);
    });
  }
  if (missing.includes("surface.oauth")) {
    await test.step("the unreleased OAuth surface refuses registration", async () => {
      expect((await fetch(at(api, "oauth/register"), post)).status).toBe(501);
    });
  }
  if (missing.includes("surface.sign_in")) {
    await test.step("the unreleased sign-in surface refuses a session call", async () => {
      const response = await fetch(at(api, "v1/me/sessions/current"), {
        ...anonymous,
        method: "DELETE",
      });
      await response.body?.cancel();
      expect(response.status).toBe(501);
    });
  }
  const listed = listedCapabilities(discovery);
  if (listed.has("surface.sign_in")) {
    const signInPage = new SignInPage(page, web);
    if (missing.includes("sign_in_methods.password")) {
      await test.step("the sign-in page omits password sign-in", async () => {
        await signInPage.open();
        await signInPage.expectPasswordUnavailable();
      });
    } else if (
      missing.includes("surface.cli_sign_in") &&
      listed.has("sign_in_methods.password")
    ) {
      await test.step("the unreleased CLI code page shows the link notice", async () => {
        const person = personAt(refusalOrg(org, "surface.cli_sign_in"), 0);
        await signInPage.signIn(loginOf(person), person.password);
        const codePage = await page.context().newPage();
        await new CliCodePage(codePage, web).expectUnavailable();
      });
    }
  }
  return false;
}

/** The org's person at `index`, for journeys that name each person. */
export function personAt(org: Org, index: number): Person {
  const person = org.people[index];
  if (!person) throw new Error(`makeOrg gave no person at ${String(index)}`);
  return person;
}

/** A space the journey made, as the CLI and MCP address it. */
export interface Space {
  readonly id: string;
  readonly slug: string;
}

/** A Space role a person joins with; `member change` raises one to admin. */
export type AddedRole = "contributor" | "viewer";

/** Creates a space as `owner`, then adds each member with their Space role. */
export async function spaceWith(
  owner: Session,
  name: string,
  members: readonly (readonly [Person, AddedRole])[] = [],
): Promise<Space> {
  const space = cliRecord<Space>(await owner.cli.run("space", "create", name));
  for (const [person, role] of members) {
    const added = await owner.cli.run(
      "member",
      "add",
      person.username,
      "--role",
      role,
      "--space",
      space.slug,
    );
    cliRecord(added);
  }
  return space;
}

/** Starts the agent's session, then joins `space` as `name` with the join code its sponsor reads. */
export async function joinSpace(
  sponsor: Session,
  agent: Agent,
  space: Space,
  name: string,
): Promise<void> {
  toolRecord(await agent.call("get_session_start"));
  const { join_code } = cliRecord<{ join_code: string }>(
    await sponsor.cli.run("space", "join-prompt", space.slug),
  );
  toolRecord(await toolWrite(agent, "join_space", { name, code: join_code }));
}

/** A task result's structured sections. */
export interface TaskResultRecord {
  readonly headline: string | null;
  readonly deliverables: readonly Record<string, unknown>[];
  readonly decisions: readonly Record<string, unknown>[];
  readonly verified: readonly Record<string, unknown>[];
  readonly open: readonly Record<string, unknown>[];
  readonly next: string | null;
  readonly confidence: {
    readonly level: string;
    readonly reason: string;
  } | null;
  readonly empty_sections: readonly string[];
}

/** The task fields journeys read, as MCP and the CLI print them. */
export interface TaskRecord {
  readonly parent: { readonly task_id: string; readonly key: string } | null;
  readonly task_id: string;
  readonly key: string;
  readonly title: string;
  readonly state: string;
  readonly person: string;
  readonly holder: string | null;
  readonly agent_name: string | null;
  readonly waiting_requests?: readonly {
    readonly id: string;
    readonly key: string;
    readonly kind: string;
  }[];
  readonly state_reason: string | null;
  readonly result: TaskResultRecord | null;
  readonly result_version: number;
  readonly failure: {
    readonly reason: string;
    readonly source: "agent" | "rule";
    readonly tried: string | null;
    readonly needs: string | null;
    readonly next: string | null;
  } | null;
  readonly cancel_reason: {
    readonly code: "duplicate" | "not_needed" | "stopped" | "wont_do";
    readonly words: string;
    readonly of: { readonly task_id: string; readonly key: string } | null;
  } | null;
  readonly side_effects: string | null;
}

/** One proposal of a Knowledge request. */
export interface ProposalRecord {
  readonly hash: string;
  readonly id: string;
  readonly revision: number;
}

/** The request fields journeys read, as MCP and the CLI print them. */
export interface RequestRecord {
  readonly id: string;
  readonly key: string;
  readonly proposals: readonly ProposalRecord[];
}

/** The only proposal of a request that asks for one change. */
export function onlyProposal(request: RequestRecord): ProposalRecord {
  expect(request.proposals).toHaveLength(1);
  const [proposal] = request.proposals;
  if (!proposal) throw new Error("The request has no proposal");
  return proposal;
}

/** A Knowledge entry's fields journeys read, as the CLI prints them. */
export interface EntryRecord {
  readonly id: string;
  readonly key: string;
  readonly version: number;
  readonly content: string;
}

export async function createEntry(
  session: Session,
  space: Space,
  path: string,
  summary: string,
  content: string,
): Promise<EntryRecord> {
  return cliRecord<EntryRecord>(
    await session.cli.run(
      "knowledge",
      "write",
      path,
      "--space",
      space.slug,
      "--summary",
      summary,
      "--content",
      content,
    ),
  );
}

export async function showEntry(
  session: Session,
  space: Space,
  key: string,
): Promise<EntryRecord> {
  return cliRecord<EntryRecord>(
    await session.cli.run("knowledge", "show", key, "--space", space.slug),
  );
}

export async function editEntryContent(
  session: Session,
  space: Space,
  entry: EntryRecord,
  content: string,
): Promise<EntryRecord> {
  return cliRecord<EntryRecord>(
    await session.cli.run(
      "knowledge",
      "edit",
      entry.id,
      "--space",
      space.slug,
      "--version",
      String(entry.version),
      "--content",
      content,
    ),
  );
}

export async function proposeEntryChange(
  agent: Agent,
  taskId: string,
  entryId: string,
  version: number,
  content: string,
): Promise<RequestRecord> {
  return toolRecord<RequestRecord>(
    await toolWrite(agent, "propose_knowledge", {
      task_id: taskId,
      action: "change",
      target_entry_id: entryId,
      version,
      rationale: "Update the shared team guide",
      content,
    }),
  );
}

/** A namespace's Inbox address under `web`. */
export function inboxAddress(web: string, namespace: string): URL {
  return at(web, `inbox?${new URLSearchParams({ namespace }).toString()}`);
}

/** Waits for the start address under `web` and checks the content when Home is absent. */
export async function waitForStartPage(page: Page, web: string): Promise<void> {
  const root = at(web, "");
  const rootWithoutSlash = root.pathname.replace(/\/+$/u, "") || "/";
  const home = needs("surface.home");
  const inbox = !home && needs("surface.inbox");
  const start = at(web, home ? "home" : inbox ? "inbox" : "");
  await page.waitForURL(
    (url) =>
      url.origin === root.origin &&
      (url.pathname === root.pathname ||
        url.pathname === rootWithoutSlash ||
        url.pathname === start.pathname),
  );
  if (home) return;
  if (inbox) await expectInboxHeading(page);
  else await expectLinkNotice(page);
}

async function expectInboxHeading(page: Page): Promise<void> {
  await expect(
    page.getByRole("heading", { level: 1, name: "Inbox", exact: true }),
  ).toBeVisible();
}

/** Expects the page to show a namespace's Inbox address in the shell of `namespaceName`: the Inbox where it is released, else the link notice. */
export async function expectInboxOpens(
  page: Page,
  web: string,
  namespaceName: string,
): Promise<void> {
  await new Shell(page, web).expectNamespace(namespaceName);
  if (needs("surface.inbox")) {
    await expectInboxHeading(page);
  } else {
    await expectLinkNotice(page);
  }
}

/** Opens a namespace's Inbox address under `web`, expects to end at `current`'s, in the shell of `namespaceName`. */
export async function openInbox(
  page: Page,
  web: string,
  namespace: string,
  namespaceName: string,
  current = namespace,
): Promise<void> {
  await page.goto(inboxAddress(web, namespace).href);
  await page.waitForURL((url) => sameAddress(url, inboxAddress(web, current)));
  await expectInboxOpens(page, web, namespaceName);
}

/** Opens a namespace's Inbox address and expects the generic page at that address. */
export async function openUnavailableInbox(
  page: Page,
  web: string,
  namespace: string,
): Promise<void> {
  const address = inboxAddress(web, namespace);
  await page.goto(address.href);
  await page.waitForURL((url) => sameAddress(url, address));
  await expectGenericPage(page);
}

/** Expects the link notice at an Inbox address on a server that hasn't released the Inbox. */
export async function expectInboxUnreleased(
  page: Page,
  web: string,
  namespace: string,
): Promise<void> {
  const address = inboxAddress(web, namespace);
  await page.goto(address.href);
  await page.waitForURL((url) => sameAddress(url, address));
  await expectLinkNotice(page);
}

/** Records an unavailable flow mode or test-target prerequisite on the capability reporter without overloading typed `test.needs`. */
export function markAbsent(
  description:
    | "target.mailbox"
    | "target.allowSignUpAddress"
    | "flow_modes.sign_up"
    | "flow_modes.recovery"
    | "flow_modes.email_change",
): void {
  test.info().annotations.push({ type: "absent", description });
}

/** Verifies `submit` triggers a main-frame document POST to the page's current address rather than an async request. */
export async function expectDocumentPost(
  page: Page,
  submit: () => Promise<void>,
): Promise<void> {
  const before = new URL(page.url());
  const [request] = await Promise.all([
    page.waitForRequest(
      (req) =>
        req.isNavigationRequest() &&
        req.frame() === page.mainFrame() &&
        req.method() === "POST" &&
        req.resourceType() === "document",
    ),
    submit(),
  ]);
  const target = new URL(request.url());
  expect(target.origin).toBe(before.origin);
  expect(target.pathname).toBe(before.pathname);
}

/** Whether the sign-in page links to Sign up for people without a setup link. */
export function signUpOffered(discovery: Discovery): boolean {
  if (!needsAll("surface.sign_up", "sign_up")) return false;
  const policy = discovery.capabilities.sign_up;
  return policy === "open" || policy === "allowlist";
}

/** Whether hosted email sign-up can proceed, matching `emailSignUpOffered` in `@lorebay/web`. */
export function hostedEmailSignUpOffered(discovery: Discovery): boolean {
  const hasSurface = needs("surface.recovery");
  const hasMode = discovery.capabilities.flow_modes.recovery !== null;
  if (!hasMode) markAbsent("flow_modes.recovery");
  return hasSurface && hasMode;
}

/** Expects a signed-out browser at the Inbox, a page that needs a sign-in, to land on sign-in returning to it. */
export async function expectSignInRequired(
  page: Page,
  web: string,
): Promise<void> {
  await new SignInPage(page, web).expectRedirectFrom(at(web, "inbox"));
}

/** Expects an HTTP answer to be a refusal: a 4xx status. */
export function httpRefusal(status: number): void {
  expect(status).toBeGreaterThanOrEqual(400);
  expect(status).toBeLessThan(500);
}

/** A person's profile as the Web API reads it, with an email change that waits for its link. */
export interface ProfileRecord {
  readonly id: string;
  readonly name: string;
  readonly username: string;
  readonly email: string | null;
  readonly email_change: {
    readonly new_address: string;
    readonly confirmed: readonly string[];
  } | null;
}

/** A namespace as the Web API reads it. */
export interface NamespaceRecord {
  readonly slug: string;
  readonly name: string;
  readonly kind: "org" | "personal";
}

/** Calls the Web API as the person signed in through the CLI. */
export async function asPerson(
  discovery: Discovery,
  session: Session,
  path: string,
  init: {
    readonly method?: string;
    readonly headers?: Record<string, string>;
    readonly body?: string;
  } = {},
): Promise<Response> {
  return fetch(at(discovery.bases.api, path), {
    ...init,
    redirect: "manual",
    headers: {
      ...init.headers,
      authorization: `Bearer ${await session.cli.accessToken()}`,
    },
  });
}

export async function deletePreviewConfirmation(
  discovery: Discovery,
  session: Session,
  path: string,
): Promise<string | undefined> {
  const preview = await asPerson(discovery, session, path, {
    method: "DELETE",
    headers: {
      "content-type": "application/json",
      "idempotency-key": newIdempotencyKey(),
    },
    body: JSON.stringify({ confirm: false }),
  });
  expect(preview.status).toBe(422);
  const { confirmation } = (await preview.json()) as { confirmation?: string };
  return confirmation;
}

/** Reads the person's profile, as their CLI sign-in. */
export async function readProfile(
  discovery: Discovery,
  session: Session,
): Promise<ProfileRecord> {
  const response = await asPerson(discovery, session, "v1/me/profile");
  expect(response.status).toBe(200);
  return (await response.json()) as ProfileRecord;
}

/** Expects the profile route of a server that hasn't released `profile` to answer 501. */
export async function expectProfileUnreleased(
  discovery: Discovery,
  session: Session,
): Promise<void> {
  const response = await asPerson(discovery, session, "v1/me/profile");
  await response.body?.cancel();
  expect(response.status).toBe(501);
}

/** Sends a profile change as the person's CLI sign-in, and gives the answer's status. */
export async function changeProfile(
  discovery: Discovery,
  session: Session,
  change: { readonly username: string } | { readonly email: string },
): Promise<number> {
  const response = await asPerson(discovery, session, "v1/me/profile", {
    method: "PATCH",
    headers: {
      "content-type": "application/json",
      "idempotency-key": newIdempotencyKey(),
    },
    body: JSON.stringify(change),
  });
  await response.body?.cancel();
  return response.status;
}

/** Finds a namespace in the account's list, which spans the CLI sign-in's selected namespace and the account's other memberships. */
export async function readNamespace(
  discovery: Discovery,
  session: Session,
  slug: string,
): Promise<NamespaceRecord> {
  const listPath = listNamespaces.path.slice(1);
  let cursor: string | null = null;
  do {
    const path =
      cursor === null
        ? listPath
        : `${listPath}?${new URLSearchParams({ cursor })}`;
    const response = await asPerson(discovery, session, path);
    expect(response.status).toBe(200);
    const page = listNamespaces.answer.parse(await response.json());
    const record = page.items.find((item) => item.slug === slug);
    if (record) {
      return { slug: record.slug, name: record.name, kind: record.kind };
    }
    cursor = page.next_cursor;
  } while (cursor !== null);
  throw new Error(`The account's namespace list has no entry for "${slug}"`);
}

export async function readNamespacePermissions(
  discovery: Discovery,
  session: Session,
  slug: string,
): Promise<ReadonlySet<string>> {
  const response = await asPerson(
    discovery,
    session,
    `v1/namespaces/${encodeURIComponent(slug)}`,
  );
  expect(response.status).toBe(200);
  return new Set(getNamespace.answer.parse(await response.json()).permissions);
}

export async function databaseAccountDiscovery(
  org: Org,
  fallbackWeb: string,
): Promise<Discovery | undefined> {
  const web = org.web ?? fallbackWeb;
  const response = await fetch(new URL("/v1/discovery", web));
  expect(
    response.ok,
    `discovery at ${web} returned ${String(response.status)}`,
  ).toBe(true);
  const discovery = discoverySchema.parse(await response.json());
  if (discovery.capabilities.flow_modes.session_token === "run")
    return discovery;
  test.info().annotations.push({
    type: "absent",
    description: "flow_modes.session_token.run",
  });
  return undefined;
}

/** Creates a fresh database-account person with `admin` and sets their password from the setup link. */
export async function addDatabasePerson(
  admin: Session,
  page: Page,
  org: Org,
  prefix = "lee",
): Promise<Person> {
  const username = `${prefix}-${randomUUID().slice(0, 8)}`;
  const added = cliRecord<{ setup_link: { url: string } }>(
    await admin.cli.run("person", "add", "Lee Park", "--username", username),
  );
  const person = { username, password: personAt(org, 0).password };
  await page.goto(added.setup_link.url);
  await page.getByLabel("New password", { exact: true }).fill(person.password);
  await page
    .getByRole("button", { name: "Save password", exact: true })
    .click();
  await page.waitForURL(
    (url) => url.pathname !== new URL(added.setup_link.url).pathname,
  );
  return person;
}
