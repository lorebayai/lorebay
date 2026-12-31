import { discoverySchema, type Discovery } from "@lorebay/web/api";
import type { BrowserContext } from "@playwright/test";

import { expect, test } from "../fixtures";
import {
  addDatabasePerson,
  browserSignInNeeds,
  needsWithRefusals,
  personAt,
} from "../flows";
import { expectLinkNotice } from "../pages/notices";
import { SecuritySettingsPage } from "../pages/security-settings";
import { Shell } from "../pages/shell";
import { SignInPage } from "../pages/sign-in";
import { loginOf, type Person } from "../target";

async function verifyPasswordChangeEndsOtherBrowser(
  openContext: (
    storageState?: Awaited<ReturnType<BrowserContext["storageState"]>>,
  ) => Promise<BrowserContext>,
  dbWeb: string,
  person: Person,
  dbDiscovery: Discovery,
) {
  const sessionMode = dbDiscovery.capabilities.flow_modes.session_token;
  const hasPasswordFlow =
    dbDiscovery.surfaces.includes("sign_in") &&
    dbDiscovery.surfaces.includes("web_api") &&
    dbDiscovery.surfaces.includes("sign_in_security") &&
    dbDiscovery.capabilities.account.includes("password") &&
    (sessionMode === "run" || sessionMode === "hosted");

  const contextA = await openContext();
  const contextB = await openContext();
  const pageA = await contextA.newPage();
  const pageB = await contextB.newPage();
  const signInA = new SignInPage(pageA, dbWeb);
  const signInB = new SignInPage(pageB, dbWeb);
  const login = loginOf(person);
  await signInA.signIn(login, person.password);
  const secA = new SecuritySettingsPage(pageA, dbWeb);
  if (!hasPasswordFlow) {
    if (!dbDiscovery.surfaces.includes("sign_in_security")) {
      await secA.visit();
      await expectLinkNotice(pageA);
    } else {
      await secA.open();
      await expect(
        pageA.getByRole("button", { name: "Change password" }),
      ).toHaveCount(0);
    }
    return;
  }

  await signInB.signIn(login, person.password);
  const secB = new SecuritySettingsPage(pageB, dbWeb);
  const nextPassword = `${person.password}-updated`;

  await secB.open();

  await secA.open();
  await pageA.getByRole("button", { name: "Change password" }).click();
  const dialogA = pageA.getByRole("dialog");
  await dialogA.getByLabel("New password").fill(nextPassword);
  await dialogA
    .getByRole("button", { name: "Change password", exact: true })
    .click();
  const doneText = "Password changed. Other browsers are signed out.";
  const done = pageA.getByRole("status").filter({ hasText: doneText });
  await expect(
    done.or(pageA.getByRole("button", { name: "Sign in", exact: true })),
  ).toBeVisible();

  if (/\/sign-in/u.test(pageA.url())) {
    await signInA.submit(login, person.password);
    const resumedDialog = pageA.getByRole("dialog");
    await expect(resumedDialog.getByLabel("New password")).toHaveValue("");
    await resumedDialog.getByLabel("New password").fill(nextPassword);
    await resumedDialog
      .getByRole("button", { name: "Change password", exact: true })
      .click();
  }
  await expect(done).toHaveText(doneText);

  // Opening a fresh page avoids racing the old page's own redirect after sign-out.
  const checkB = await contextB.newPage();
  await new SecuritySettingsPage(checkB, dbWeb).visit();
  await expect(checkB).toHaveURL(/\/sign-in/u);

  // Held live reads keep the open dialog from noticing the sign-out before the save.
  await contextA.route(/\/web\/(live|counts)/u, () => {});
  await secA.open();
  await pageA.getByRole("button", { name: "Change password" }).click();
  await dialogA.getByLabel("New password").fill(`${nextPassword}-again`);
  const elsewhere = await openContext(await contextA.storageState());
  const elsewherePage = await elsewhere.newPage();
  await new SecuritySettingsPage(elsewherePage, dbWeb).open();
  await new Shell(elsewherePage, dbWeb).signOut();
  await dialogA
    .getByRole("button", { name: "Change password", exact: true })
    .click();
  await expect(
    pageA.getByText("Your sign-in ended. Your password wasn’t saved."),
  ).toBeVisible();
}

test("web/account/accounts: Change how I sign in", async ({
  openContext,
  target,
  discovery,
  page,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...browserSignInNeeds,
      "surface.web_api",
    ))
  ) {
    return;
  }
  const session = await signIn(org, personAt(org, 0));
  const web = org.web ?? discovery.bases.web;
  const security = new SecuritySettingsPage(session.page, web);

  if (!test.needs("surface.sign_in_security")) {
    await test.step("the unreleased security page shows a link notice", async () => {
      await security.visit();
      await expectLinkNotice(session.page);
    });
    return;
  }

  await test.step("my password shows without identity linking actions", async () => {
    await security.open();
    const ways = session.page.getByRole("region", {
      name: "Ways to sign in",
      exact: true,
    });
    await expect(ways.getByText("Password", { exact: true })).toBeVisible();
    await expect(ways.getByText(/^(Set|Changed )/u)).toBeVisible();
    await expect(
      ways.getByRole("button", { name: /^(Link|Unlink) /u }),
    ).toHaveCount(0);
    if (discovery.capabilities.sign_in_methods.oidc.length === 0) {
      await expect(
        ways.locator('[data-slot="settings-row-content"]'),
      ).toHaveCount(1);
      await expect(ways.getByText("Not linked", { exact: true })).toHaveCount(
        0,
      );
    }
  });

  await test.step("changing the password asks for a fresh sign-in and signs out other browsers", async () => {
    const dbOrg = await target.makeOrg(1, {
      own: true,
      databaseAccounts: true,
    });
    const dbWeb = dbOrg.web ?? web;
    const response = await fetch(new URL("/v1/discovery", dbWeb));
    expect(
      response.ok,
      `discovery at ${dbWeb} returned ${String(response.status)}`,
    ).toBe(true);
    const dbDiscovery = discoverySchema.parse(await response.json());
    const sessionMode = dbDiscovery.capabilities.flow_modes.session_token;
    const hasPasswordFlow =
      dbDiscovery.surfaces.includes("sign_in") &&
      dbDiscovery.surfaces.includes("web_api") &&
      dbDiscovery.surfaces.includes("sign_in_security") &&
      dbDiscovery.capabilities.account.includes("password") &&
      (sessionMode === "run" || sessionMode === "hosted");
    // Use a fresh account so parallel journeys sharing a database-accounts server keep the admin password.
    const account =
      hasPasswordFlow &&
      sessionMode === "run" &&
      dbDiscovery.surfaces.includes("cli_sign_in") &&
      dbDiscovery.surfaces.includes("oauth") &&
      dbDiscovery.capabilities.sign_in_methods.device_code
        ? await addDatabasePerson(
            await signIn(dbOrg, personAt(dbOrg, 0)),
            page,
            dbOrg,
            "sec",
          )
        : personAt(dbOrg, 0);
    await verifyPasswordChangeEndsOtherBrowser(
      openContext,
      dbWeb,
      account,
      dbDiscovery,
    );
  });
});
