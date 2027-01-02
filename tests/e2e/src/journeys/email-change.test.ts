import { randomUUID } from "node:crypto";

import type { Discovery } from "@lorebay/web/api";
import type { BrowserContext, Page } from "@playwright/test";

import { expect, test, type Session } from "../fixtures";
import {
  changeProfile,
  expectProfileUnreleased,
  markAbsent,
  needsAll,
  needsWithRefusals,
  personAt,
  type ProfileRecord,
  readProfile,
  signInNeeds,
} from "../flows";
import { MailboxReader } from "../mailbox";
import { EmailLinkPage } from "../pages/account-entry";
import { ProfileSettingsPage } from "../pages/profile-settings";
import { Shell } from "../pages/shell";
import { SignInPage } from "../pages/sign-in";
import { loginOf } from "../target";

type OpenContext = (
  storageState?: Awaited<ReturnType<BrowserContext["storageState"]>>,
) => Promise<BrowserContext>;

async function checkUnavailableEmailChange(
  discovery: Discovery,
  session: Session,
  before: ProfileRecord,
  newEmail: string,
  web: string,
): Promise<boolean> {
  if (!needsAll("account.email_change")) {
    await test.step("an email change is refused and starts nothing", async () => {
      expect(await changeProfile(discovery, session, { email: newEmail })).toBe(
        501,
      );
      expect(await readProfile(discovery, session)).toEqual(before);
    });
    return false;
  }
  const mode = discovery.capabilities.flow_modes.email_change;
  if (mode === "run" && !test.needs("notifier_channels.email")) {
    await test.step("without email delivery, Profile offers no email change", async () => {
      await new ProfileSettingsPage(session.page, web).open();
      await expect(
        session.page.getByRole("button", { name: "Edit email", exact: true }),
      ).toHaveCount(0);
    });
    return false;
  }
  if (mode !== "run" && mode !== "hosted") {
    markAbsent("flow_modes.email_change");
    await new ProfileSettingsPage(session.page, web).open();
    await expect(
      session.page.getByRole("button", { name: "Edit email", exact: true }),
    ).toHaveCount(0);
    return false;
  }
  return true;
}

async function confirmEmailChangeLinks(
  page: Page,
  web: string,
  mailbox: MailboxReader,
  currentEmail: string | null,
  newEmail: string,
): Promise<void> {
  const newLink = await mailbox.waitForConfirmLink(newEmail, "email_change");
  await page.goto(newLink.url);
  const linkPage = new EmailLinkPage(page, web);
  await linkPage.expectConfirm();
  await linkPage.confirm();
  if (await linkPage.expectEmailChangeOtherPending()) {
    if (!currentEmail) {
      throw new Error(
        "Email change asked for the previous address's confirmation without a current email",
      );
    }
    const oldLink = await mailbox.waitForConfirmLink(
      currentEmail,
      "email_change",
    );
    await page.goto(oldLink.url);
    await linkPage.expectConfirm();
    await linkPage.confirm();
    expect(await linkPage.expectEmailChangeOtherPending()).toBe(false);
  }
}

async function verifyNewEmailSignIn(
  openContext: OpenContext,
  web: string,
  browserPage: Page,
  newEmail: string,
  password: string,
  username: string,
): Promise<void> {
  await browserPage.getByRole("link", { name: "Profile", exact: true }).click();
  await browserPage.waitForURL(/\/settings\/profile/u);
  await new Shell(browserPage, web).signOut();

  const freshPage = await (await openContext()).newPage();
  await new SignInPage(freshPage, web).signIn(newEmail, password);
  const verifiedProfile = new ProfileSettingsPage(freshPage, web);
  await verifiedProfile.open();
  await verifiedProfile.expectDetails({ username, email: newEmail });
}

test("core/account/accounts: Change my email only where the account store offers it", async ({
  target,
  discovery,
  page,
  signIn,
  openContext,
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
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  if (!test.needs("surface.profile")) {
    await test.step("the unreleased profile route refuses", async () => {
      await expectProfileUnreleased(discovery, session);
    });
    return;
  }
  const before = await readProfile(discovery, session);
  const newEmail = `email-change-${randomUUID()}@example.com`;
  const web = org.web ?? discovery.bases.web;
  if (
    !(await checkUnavailableEmailChange(
      discovery,
      session,
      before,
      newEmail,
      web,
    ))
  ) {
    return;
  }

  const login = loginOf(person);
  const browserPage = await (await openContext()).newPage();
  const signInPage = new SignInPage(browserPage, web);
  await signInPage.signIn(login, person.password);
  const mailbox = target.mailbox
    ? new MailboxReader(target.mailbox.url)
    : undefined;
  if (mailbox && before.email) await mailbox.ignoreExisting(before.email);

  const profilePage = new ProfileSettingsPage(browserPage, web);
  await profilePage.open();
  await profilePage.changeEmail(newEmail, () =>
    signInPage.submit(login, person.password),
  );
  const afterStart = await readProfile(discovery, session);
  expect(afterStart.email).toBe(before.email);
  expect(afterStart.email_change?.new_address).toBe(newEmail);
  if (!mailbox) {
    markAbsent("target.mailbox");
    return;
  }

  await confirmEmailChangeLinks(
    browserPage,
    web,
    mailbox,
    before.email,
    newEmail,
  );
  const afterConfirm = await readProfile(discovery, session);
  expect(afterConfirm.id).toBe(before.id);
  expect(afterConfirm.username).toBe(before.username);
  expect(afterConfirm.email).toBe(newEmail);
  expect(afterConfirm.email_change).toBeNull();
  await verifyNewEmailSignIn(
    openContext,
    web,
    browserPage,
    newEmail,
    person.password,
    before.username,
  );
});
