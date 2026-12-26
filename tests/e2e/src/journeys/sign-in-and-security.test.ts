import { expect, test } from "../fixtures";
import { browserSignInNeeds, needsWithRefusals, personAt } from "../flows";
import { expectLinkNotice } from "../pages/notices";
import { SecuritySettingsPage } from "../pages/security-settings";

test("web/account/accounts: Change how I sign in", async ({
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
    await expect(
      ways.getByText("Email and password", { exact: true }),
    ).toBeVisible();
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

  if (discovery.capabilities.flow_modes.session_token !== "run") {
    return;
  }

  await test.step("changing the password asks for a fresh sign-in and signs out other browsers", async () => {
    const dbOrg = await target.makeOrg(1, {
      own: true,
      databaseAccounts: true,
    });
    const person = personAt(dbOrg, 0);
    const dbWeb = dbOrg.web ?? web;
    const browserA = await signIn(dbOrg, person);
    const browserB = await signIn(dbOrg, person);
    const secA = new SecuritySettingsPage(browserA.page, dbWeb);
    const secB = new SecuritySettingsPage(browserB.page, dbWeb);
    const nextPassword = `${person.password}-updated`;

    await secA.open();
    await browserA.page
      .getByRole("button", { name: "Change password" })
      .click();
    await browserA.page.getByLabel("New password").fill(nextPassword);
    await browserA.page.getByRole("button", { name: "Save password" }).click();
    await expect(browserA.page).toHaveURL(/\/sign-in/u);
    await browserA.page.getByLabel("Password").fill(person.password);
    await browserA.page.getByRole("button", { name: "Sign in" }).click();
    await expect(browserA.page.getByLabel("New password")).toBeVisible();
    await browserA.page.getByLabel("New password").fill(nextPassword);
    await browserA.page.getByRole("button", { name: "Save password" }).click();
    await expect(
      browserA.page.getByText(/Password changed|Changed /u),
    ).toBeVisible();

    await secB.visit();
    await expect(browserB.page).toHaveURL(/\/sign-in/u);
  });
});
