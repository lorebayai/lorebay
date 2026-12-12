import { randomUUID } from "node:crypto";

import { test } from "../fixtures";
import { browserSignInNeeds, needsWithRefusals, personAt } from "../flows";
import { expectLinkNotice } from "../pages/notices";
import { Shell } from "../pages/shell";
import { UnsubscribePage } from "../pages/unsubscribe";

test("web/catch-up/notifications: Open an unsubscribe link signed out, outside the shell", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const web = discovery.bases.web;
  if (test.needs("surface.unsubscribe")) {
    await test.step("a link that doesn't parse says so, signed out and outside the shell", async () => {
      const unsubscribe = new UnsubscribePage(page, web);
      await unsubscribe.open(randomUUID());
      await unsubscribe.expectInvalid();
      await new Shell(page, web).expectNone();
    });
    return;
  }

  // TODO(#676): a signed-out person at an unreleased unsubscribe link goes through sign-in.
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals({ discovery, page, org }, ...browserSignInNeeds))
  ) {
    return;
  }
  const { page: signedIn } = await signIn(org, personAt(org, 0));
  await test.step("an unreleased unsubscribe link shows a signed-in person the link notice", async () => {
    await new UnsubscribePage(signedIn, web).open(randomUUID());
    await expectLinkNotice(signedIn);
  });
});
