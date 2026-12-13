import { randomUUID } from "node:crypto";

import { test } from "../fixtures";
import {
  browserSignInNeeds,
  inboxAddress,
  needsWithRefusals,
  openInbox,
  personAt,
} from "../flows";
import { expectGenericPage } from "../pages/notices";

test("core/shell/addresses: Rename an org and find its old address gone", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const org = await target.makeOrg(1, { own: true });
  if (
    !(await needsWithRefusals({ discovery, page, org }, ...browserSignInNeeds))
  ) {
    return;
  }
  const { page: signedIn } = await signIn(org, personAt(org, 0));
  const web = org.web ?? discovery.bases.web;

  await test.step("the org's Inbox address opens in its shell", async () => {
    await openInbox(signedIn, web, org.slug, org.name);
  });

  const renamed = await target.renameOrg(
    org,
    `renamed-${randomUUID().slice(0, 8)}`,
  );

  await test.step("the new slug opens the org on the same page, still signed in", async () => {
    await openInbox(signedIn, web, renamed.slug, renamed.name);
  });

  await test.step("the old slug opens the generic page", async () => {
    await signedIn.goto(inboxAddress(web, org.slug).href);
    await expectGenericPage(signedIn);
  });
});
