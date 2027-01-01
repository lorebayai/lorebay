import type { Page } from "@playwright/test";

import { at } from "../address";
import { expect, test } from "../fixtures";
import { browserSignInNeeds, needsWithRefusals, personAt } from "../flows";
import { expectLinkNotice } from "../pages/notices";
import { SecuritySettingsPage } from "../pages/security-settings";
import { SignInPage } from "../pages/sign-in";
import { loginOf, type Target } from "../target";

/** Turns two-step sign-in on from Sign-in & security and gives a way to get its codes. */
async function turnOn(page: Page, target: Target): Promise<() => string> {
  await page.getByRole("button", { name: "Set up" }).click();
  const dialog = page.getByRole("dialog");
  const disclosure = dialog.getByRole("button", { name: "Can’t scan it?" });
  const key = dialog.locator("code").filter({ visible: true });
  await expect(disclosure.or(key).first()).toBeVisible();
  if (await disclosure.isVisible()) await disclosure.click();
  const secret = (await key.innerText()).replace(/\s/gu, "");
  const code = () => {
    if (!target.secondStepCode)
      throw new Error("The target offers two-step sign-in but gives no codes");
    return target.secondStepCode(secret);
  };
  await dialog.getByRole("button", { name: "Continue" }).click();
  const codeControl = dialog.getByLabel("Code from your authenticator app");
  await expect(codeControl).toBeVisible();
  const automatic = await dialog
    .locator('[data-slot="otp-input-control"]')
    .count();
  await codeControl.fill(code());
  const verify = dialog.getByRole("button", { name: "Turn on", exact: true });
  const saved = dialog.getByRole("button", { name: "I saved them" });
  const done = dialog.getByRole("button", { name: "Done", exact: true });
  // Plain-field hosts submit explicitly, while the six-box input submits on fill.
  if (!automatic) await verify.click();
  await expect(saved.or(done)).toBeVisible();
  if (await saved.isVisible()) await saved.click();
  await done.click();
  return code;
}

test("web/account/accounts: Sign in on the sign-in page and land where I was going", async ({
  target,
  discovery,
  page,
  openContext,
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
  const web = org.web ?? discovery.bases.web;
  const person = personAt(org, 0);
  const signIn = new SignInPage(page, web);
  const destination = at(web, "settings/security");
  const landing = new URL(destination);
  landing.searchParams.set("namespace", org.slug);

  await test.step("a protected address sends me to sign in and back", async () => {
    await signIn.expectRedirectFrom(destination);
    await signIn.submit(loginOf(person), person.password);
    await page.waitForURL(landing.href);
  });

  if (!test.needs("surface.sign_in_security")) {
    await expectLinkNotice(page);
    return;
  }
  const security = new SecuritySettingsPage(page, web);
  const section = page.getByRole("group", { name: "Two-step sign-in" });
  await security.open();
  if (
    !test.needs("surface.second_step") ||
    !test.needs("account.second_step")
  ) {
    await expect(section).toHaveCount(0);
    return;
  }

  const code = await turnOn(page, target);
  await expect(section.getByText(/^On since /u)).toBeVisible();

  await test.step("the next sign-in asks for a code, then goes on", async () => {
    const other = await (await openContext()).newPage();
    const again = new SignInPage(other, web);
    await again.expectRedirectFrom(destination);
    await again.submit(loginOf(person), person.password);
    const field = other.getByLabel("Authenticator code");
    await expect(field).toBeVisible();
    const automatic = await other
      .locator('[data-slot="otp-input-control"]')
      .count();
    await field.fill(code());
    if (!automatic)
      await other.getByRole("button", { name: "Continue" }).click();
    await other.waitForURL(landing.href);
  });
});
