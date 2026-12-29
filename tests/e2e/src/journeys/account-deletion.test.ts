import { randomUUID } from "node:crypto";

import { expect, test, type Session } from "../fixtures";
import { cliRecord, personAt } from "../flows";
import { AccountDeletionPage } from "../pages/account-deletion";
import { expectGenericPage } from "../pages/notices";
import { SignInPage } from "../pages/sign-in";
import { loginOf, type Org, type Person } from "../target";
import type { Page } from "@playwright/test";

async function addDatabasePerson(
  admin: Session,
  page: Page,
  org: Org,
): Promise<Person> {
  const username = `lee-${randomUUID().slice(0, 8)}`;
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

async function deletionLink(session: Session): Promise<string> {
  const opened = await session.cli.spawnWithBrowser("account", "delete");
  expect((await opened.wait()).exitCode).toBe(5);
  return opened.url;
}

test("web/account/accounts: delete from the CLI through the step-up page", async ({
  target,
  discovery,
  signIn,
  page,
}) => {
  const org = await target.makeOrg(1, { own: true, databaseAccounts: true });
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
  await new SignInPage(session.page, org.web ?? discovery.bases.web).submit(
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
  signIn,
}) => {
  const org = await target.makeOrg(1);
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
  const owner = await signIn(org, personAt(org, 0));
  const other = await signIn(org, personAt(org, 1));
  const web = org.web ?? discovery.bases.web;
  const link = await deletionLink(owner);
  await other.page.goto(link);
  await expectGenericPage(other.page);
  await owner.page.goto(new URL("u/00000000", web.replace(/\/?$/u, "/")).href);
  await expectGenericPage(owner.page);
  await new SignInPage(page, web).expectRedirectFrom(new URL(link));
  await new SignInPage(page, web).submit(
    loginOf(personAt(org, 0)),
    personAt(org, 0).password,
  );
  await expect(
    page.getByRole("heading", { name: "Delete your account?", exact: true }),
  ).toBeVisible();
});
