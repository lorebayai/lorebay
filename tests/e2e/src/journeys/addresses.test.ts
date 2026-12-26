import { randomUUID } from "node:crypto";

import { at, sameAddress } from "../address";
import { test } from "../fixtures";
import {
  browserSignInNeeds,
  inboxAddress,
  needsWithRefusals,
  openInbox,
  personAt,
} from "../flows";
import { expectGenericPage } from "../pages/notices";

test("web/shell/navigation: Open the Inbox address, an unknown address and a namespace I'm not in", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const org = await target.makeOrg(2);
  if (
    !(await needsWithRefusals({ discovery, page, org }, ...browserSignInNeeds))
  ) {
    return;
  }
  const { page: signedIn } = await signIn(org, personAt(org, 0));
  const web = discovery.bases.web;

  await test.step("the org's Inbox address opens in its shell", async () => {
    await openInbox(signedIn, web, org.slug, org.name);
  });

  await test.step("an unknown address opens the generic page", async () => {
    const address = at(web, `no-such-page-${randomUUID()}`);
    await signedIn.goto(address.href);
    await signedIn.waitForURL((url) => sameAddress(url, address));
    await expectGenericPage(signedIn);
  });

  await test.step("another person's namespace opens the generic page", async () => {
    const address = inboxAddress(web, personAt(org, 1).username);
    await signedIn.goto(address.href);
    await signedIn.waitForURL((url) => sameAddress(url, address));
    await expectGenericPage(signedIn);
  });

  if (discovery.surfaces.includes("namespace_settings")) {
    await test.step("another organization's export address opens the generic page", async () => {
      const otherOrg = await target.makeOrg(1);
      const address = at(web, `${otherOrg.slug}/settings/export`);
      await signedIn.goto(address.href);
      await signedIn.waitForURL((url) => sameAddress(url, address));
      await expectGenericPage(signedIn);
    });
  }
});
