import { randomUUID } from "node:crypto";

import { test } from "../fixtures";
import {
  browserSignInNeeds,
  needsWithRefusals,
  openInbox,
  openUnavailableInbox,
  personAt,
} from "../flows";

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

  // A live refresh on the old address can abort a navigation there; targets may omit live.
  const reopened = await signedIn.context().newPage();

  await test.step("the new slug opens the org on a new page, still signed in", async () => {
    await openInbox(reopened, web, renamed.slug, renamed.name);
  });

  await test.step("the old slug opens the generic page", async () => {
    await openUnavailableInbox(reopened, web, org.slug);
  });
});
