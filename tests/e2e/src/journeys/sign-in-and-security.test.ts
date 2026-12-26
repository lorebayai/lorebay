import { expect, test } from "../fixtures";
import { browserSignInNeeds, needsWithRefusals, personAt } from "../flows";
import { expectLinkNotice } from "../pages/notices";
import { SecuritySettingsPage } from "../pages/security-settings";
import { SignInPage } from "../pages/sign-in";

test("web/account/accounts: Change how I sign in", async ({
  browser,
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

  await test.step("changing the password asks for a fresh sign-in and signs out other browsers", async () => {
    const dbOrg = await target.makeOrg(1, {
      own: true,
      databaseAccounts: true,
    });
    const person = personAt(dbOrg, 0);
    const dbWeb = dbOrg.web ?? web;
    const contextA = await browser.newContext();
    const contextB = await browser.newContext();
    try {
      const pageA = await contextA.newPage();
      const pageB = await contextB.newPage();
      const signInA = new SignInPage(pageA, dbWeb);
      const signInB = new SignInPage(pageB, dbWeb);
      await signInA.signIn(person.username, person.password);
      await signInB.signIn(person.username, person.password);
      const secA = new SecuritySettingsPage(pageA, dbWeb);
      const secB = new SecuritySettingsPage(pageB, dbWeb);
      const nextPassword = `${person.password}-updated`;

      await secA.open();
      await pageA.getByRole("button", { name: "Change password" }).click();
      const dialogA = pageA.getByRole("dialog");
      await dialogA.getByLabel("New password").fill(nextPassword);
      await dialogA
        .getByRole("button", { name: "Change password", exact: true })
        .click();
      await expect(pageA).toHaveURL(/\/sign-in/u);

      await secB.open();

      await signInA.submit(person.username, person.password);
      const resumedDialog = pageA.getByRole("dialog");
      await expect(resumedDialog.getByLabel("New password")).toBeVisible();
      await resumedDialog.getByLabel("New password").fill(nextPassword);
      await resumedDialog
        .getByRole("button", { name: "Change password", exact: true })
        .click();
      await expect(pageA.getByText(/Password changed|Changed /u)).toBeVisible();

      await secB.visit();
      await expect(pageB).toHaveURL(/\/sign-in/u);
    } finally {
      await contextA.close();
      await contextB.close();
    }
  });
});
