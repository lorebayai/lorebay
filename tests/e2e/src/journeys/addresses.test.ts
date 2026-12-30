import { randomUUID } from "node:crypto";

import { at, sameAddress } from "../address";
import { expect, test } from "../fixtures";
import {
  browserSignInNeeds,
  cliRecord,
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
  const owner = await signIn(org, personAt(org, 0));
  const outsider = await signIn(org, personAt(org, 1));
  const signedIn = owner.page;
  const web = discovery.bases.web;

  await test.step("the org's Inbox address opens in its shell", async () => {
    await openInbox(signedIn, web, org.slug, org.name);
  });

  await test.step("an unknown address opens the generic page", async () => {
    const address = at(web, `no-such-page-${randomUUID()}`);
    await signedIn.goto(address.href);
    await signedIn.waitForURL((url) => sameAddress(url, address));
    await expectGenericPage(signedIn);
    await expect(
      signedIn.getByText(
        "The link may be old, or you may not have access. Ask the person who sent it.",
      ),
    ).toBeVisible();
  });

  await test.step("another person's namespace opens the generic page", async () => {
    const address = inboxAddress(web, personAt(org, 1).username);
    await signedIn.goto(address.href);
    await signedIn.waitForURL((url) => sameAddress(url, address));
    await expectGenericPage(signedIn);
  });

  await test.step("an outsider sees the generic page for a private space with no metadata or wrong-account copy", async () => {
    const privateSpace = cliRecord<{ slug: string }>(
      await owner.cli.run(
        "space",
        "create",
        "Secret Merger",
        "--visibility",
        "private",
      ),
    );
    const spaceUrl = at(web, `${org.slug}/${privateSpace.slug}`);
    await owner.page.goto(spaceUrl.href);
    if (test.needs("surface.space_pages")) {
      await expect(owner.page.getByText("Secret Merger").first()).toBeVisible();
    }
    await outsider.page.goto(spaceUrl.href);
    await expectGenericPage(outsider.page);
    await expect(outsider.page.getByText("Secret Merger")).toHaveCount(0);
    await expect(
      outsider.page.getByText("This is for another account"),
    ).toHaveCount(0);
  });
});
