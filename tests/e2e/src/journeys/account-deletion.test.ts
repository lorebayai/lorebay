import { discoverySchema, type Discovery } from "@lorebay/web/api";

import { expect, test, type Session } from "../fixtures";
import {
  addDatabasePerson,
  asPerson,
  expectProfileUnreleased,
  needsAll,
  needsWithRefusals,
  personAt,
  signInNeeds,
} from "../flows";
import { AccountDeletionPage } from "../pages/account-deletion";
import { expectGenericPage } from "../pages/notices";
import { SignInPage } from "../pages/sign-in";
import { loginOf, type Org } from "../target";

const handOffSurfaces = ["web", "step_up", "short_links", "account_deletion"];
const handOffNeeds = [
  ...handOffSurfaces.map((surface) => `surface.${surface}` as const),
  "surface.profile",
] as const;

async function deletionLink(session: Session): Promise<string> {
  const opened = await session.cli.spawnWithBrowser("account", "delete");
  expect((await opened.wait()).exitCode).toBe(5);
  return opened.url;
}

async function checkDeletionUnavailable(
  discovery: Discovery,
  org: Org,
  signIn: (
    org: Org,
    person: { username: string; password: string; login?: string },
  ) => Promise<Session>,
) {
  const session = await signIn(org, personAt(org, 0));
  if (
    !handOffSurfaces.every((surface) => discovery.surfaces.includes(surface))
  ) {
    const refused = await session.cli.run("account", "delete");
    expect(refused.exitCode).toBe(7);
    expect(refused.problem?.code).toBe("server.feature_unsupported");
    const response = await asPerson(discovery, session, "v1/me/account", {
      method: "DELETE",
    });
    await response.body?.cancel();
    expect(response.status).toBe(501);
  }
  if (!discovery.surfaces.includes("profile")) {
    await expectProfileUnreleased(discovery, session);
  }
}

test("web/account/accounts: delete from the CLI through the step-up page", async ({
  target,
  discovery,
  signIn,
  page,
}) => {
  if (!needsAll(...signInNeeds, "surface.web_api")) return;
  if (!needsAll(...handOffNeeds)) {
    await checkDeletionUnavailable(discovery, await target.makeOrg(1), signIn);
    return;
  }
  if (!test.needs("surface.server_settings")) return;
  const org = await target.makeOrg(1, { own: true, databaseAccounts: true });
  const web = org.web ?? discovery.bases.web;
  const response = await fetch(new URL("/v1/discovery", web));
  expect(
    response.ok,
    `discovery at ${web} returned ${String(response.status)}`,
  ).toBe(true);
  const dbDiscovery = discoverySchema.parse(await response.json());
  if (dbDiscovery.capabilities.flow_modes.session_token !== "run") {
    test.info().annotations.push({
      type: "absent",
      description: "flow_modes.session_token.run",
    });
    return;
  }
  const admin = await signIn(org, personAt(org, 0));
  const person = await addDatabasePerson(admin, page, org);
  const session = await signIn(org, person);
  const view = new AccountDeletionPage(session.page);
  const link = await deletionLink(session);
  await view.open(link);
  await view.expectSummary();
  await session.page.getByRole("button", { name: "Show 1 more" }).click();
  await expect(session.page.getByText("Also ends")).toBeVisible();
  await expect(
    session.page.locator("li").filter({ hasText: "CLI sign-ins" }),
  ).toContainText("1");
  await view.confirm("another-person");
  await view.expectRefusal(`Type ${person.username} to delete your account.`);
  expect((await session.cli.run("profile", "show")).exitCode).toBe(0);
  await view.confirm(person.username);
  await expect(session.page).toHaveURL(/\/sign-in\?/u);
  await new SignInPage(session.page, web).submit(
    loginOf(person),
    person.password,
  );
  await expect(session.page).toHaveURL(/\/account-deleted$/u);
  await expect(
    session.page.getByRole("heading", {
      name: "Your account is deleted",
      exact: true,
    }),
  ).toBeVisible();
  expect((await session.cli.run("profile", "show")).exitCode).toBe(3);
});

test("web/account/accounts: CLI deletion shows the server's refusal", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      "surface.web_api",
    ))
  ) {
    return;
  }
  if (!needsAll(...handOffNeeds)) {
    await checkDeletionUnavailable(discovery, org, signIn);
    return;
  }
  if (!test.needs("flow_modes.session_token.none")) return;
  const session = await signIn(org, personAt(org, 0));
  const view = new AccountDeletionPage(session.page);
  await view.open(await deletionLink(session));
  await view.expectRefusal(
    "Your account comes from this server's users file, so it can't be deleted here.",
  );
  await expect(
    session.page.getByRole("button", {
      name: "Delete account",
      exact: true,
    }),
  ).toHaveCount(0);
  expect((await session.cli.run("profile", "show")).exitCode).toBe(0);
});

test("web/account/accounts: unknown and another person's deletion links stay private", async ({
  target,
  discovery,
  signIn,
  page,
}) => {
  const org = await target.makeOrg(2);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      "surface.web_api",
    ))
  ) {
    return;
  }
  if (!needsAll(...handOffNeeds)) {
    await checkDeletionUnavailable(discovery, org, signIn);
    return;
  }
  const other = await signIn(org, personAt(org, 0));
  const member = await signIn(org, personAt(org, 1));
  const web = org.web ?? discovery.bases.web;
  const link = await deletionLink(member);
  await other.page.goto(link);
  await expectGenericPage(other.page);
  await member.page.goto(new URL("u/00000000", web.replace(/\/?$/u, "/")).href);
  await expectGenericPage(member.page);
  await new SignInPage(page, web).expectRedirectFrom(new URL(link));
  await new SignInPage(page, web).submit(
    loginOf(personAt(org, 1)),
    personAt(org, 1).password,
  );
  await expect(
    page.getByRole("heading", { name: "Delete your account?", exact: true }),
  ).toBeVisible();
});
