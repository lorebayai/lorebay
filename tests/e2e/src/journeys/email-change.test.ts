import { randomUUID } from "node:crypto";

import { expect, test } from "../fixtures";
import {
  changeProfile,
  expectProfileUnreleased,
  httpRefusal,
  needsAll,
  needsWithRefusals,
  personAt,
  readProfile,
  signInNeeds,
} from "../flows";
import { ProfileSettingsPage } from "../pages/profile-settings";

test("core/account/accounts: Change my email only where the account store offers it", async ({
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
  const session = await signIn(org, personAt(org, 0));
  if (!test.needs("surface.profile")) {
    await test.step("the unreleased profile route refuses", async () => {
      await expectProfileUnreleased(discovery, session);
    });
    return;
  }
  const before = await readProfile(discovery, session);
  const email = `${randomUUID()}@example.com`;

  if (!needsAll("account.email_change")) {
    await test.step("an email change is refused and starts nothing", async () => {
      httpRefusal(await changeProfile(discovery, session, { email }));
      expect(await readProfile(discovery, session)).toEqual(before);
    });
    return;
  }
  // A hosted email change runs on the platform, which only a host's own journeys reach.
  if (!needsAll("flow_modes.email_change.run", "notifier_channels.email")) {
    if (discovery.capabilities.flow_modes.email_change === "run") {
      await test.step("without email delivery, Profile offers no email change", async () => {
        const web = org.web ?? discovery.bases.web;
        await new ProfileSettingsPage(session.page, web).open();
        await expect(
          session.page.getByRole("button", { name: "Edit email", exact: true }),
        ).toHaveCount(0);
      });
    }
    return;
  }
  await test.step("the change waits for its link, and my email stays until then", async () => {
    expect(await changeProfile(discovery, session, { email })).toBe(200);
    const after = await readProfile(discovery, session);
    expect(after.email).toBe(before.email);
    expect(after.email_change?.new_address).toBe(email);
  });
});
