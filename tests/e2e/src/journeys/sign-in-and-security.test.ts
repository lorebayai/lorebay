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
});
