import { randomUUID } from "node:crypto";

import { expect, test } from "../fixtures";
import {
  changeProfile,
  expectProfileUnreleased,
  httpRefusal,
  inboxAddress,
  needsAll,
  needsWithRefusals,
  openInbox,
  personAt,
  readNamespace,
  readProfile,
  signInNeeds,
} from "../flows";
import { expectGenericPage } from "../pages/notices";
import { ProfileSettingsPage } from "../pages/profile-settings";

test("core/shell/addresses: Change my username and find my old address gone", async ({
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
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const web = discovery.bases.web;
  const personal = await readNamespace(discovery, session, person.username);
  expect(personal.kind).toBe("personal");
  const wanted = `renamed-${randomUUID().slice(0, 8)}`;

  if (!test.needs("surface.profile")) {
    await test.step("the unreleased profile route refuses, and my address stays", async () => {
      await expectProfileUnreleased(discovery, session);
      await openInbox(session.page, web, personal.slug, personal.name);
    });
    return;
  }
  const before = await readProfile(discovery, session);
  if (!needsAll("account.username_change")) {
    await test.step("a username change is refused, and my username and address stay", async () => {
      httpRefusal(
        await changeProfile(discovery, session, { username: wanted }),
      );
      expect(await readProfile(discovery, session)).toEqual(before);
      await openInbox(session.page, web, personal.slug, personal.name);
    });
    return;
  }

  await test.step("I change my username on Settings › Profile", async () => {
    const settings = new ProfileSettingsPage(session.page, web);
    await settings.open();
    await settings.changeUsername(wanted);
    expect((await readProfile(discovery, session)).username).toBe(wanted);
  });

  await test.step("my Personal namespace opens at my new username", async () => {
    const renamed = await readNamespace(discovery, session, wanted);
    await openInbox(session.page, web, renamed.slug, renamed.name);
  });

  await test.step("my old username opens the generic page", async () => {
    await session.page.goto(inboxAddress(web, personal.slug).href);
    await expectGenericPage(session.page);
  });
});
