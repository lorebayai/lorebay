import { randomUUID } from "node:crypto";

import { at, sameAddress } from "../address";
import { expect, test } from "../fixtures";
import {
  browserSignInNeeds,
  cliRecord,
  createEntry,
  inboxAddress,
  needsWithRefusals,
  openInbox,
  personAt,
} from "../flows";
import { KnowledgePage } from "../pages/knowledge";
import { expectGenericPage } from "../pages/notices";
import { loginOf } from "../target";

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

  await test.step("an outsider sees the exact same generic page for a missing address and a private removed record with no leaks", async () => {
    const privateSpace = cliRecord<{ id: string; slug: string; name: string }>(
      await owner.cli.run(
        "space",
        "create",
        "Secret Merger",
        "--visibility",
        "private",
      ),
    );
    const spaceUrl = at(web, `${org.slug}/${privateSpace.slug}`);
    let protectedUrl = spaceUrl;

    if (test.needs("surface.space_pages") && test.needs("surface.web_api")) {
      await createEntry(
        owner,
        privateSpace,
        "policies/secret-policy",
        "Secret policy",
        "Confidential merger policy.",
      );
      const knowledge = new KnowledgePage(owner.page, web);
      protectedUrl = knowledge.address(
        org.slug,
        privateSpace.slug,
        "policies",
        "secret-policy",
      );
      await owner.page.goto(protectedUrl.href);
      await knowledge.removeEntry("Secret policy");
      await expect(owner.page.getByText("Secret policy").first()).toBeVisible();
      await expect(owner.page.getByText(/removed this on/u)).toBeVisible();
      await expect(
        owner.page.getByRole("link", { name: "Open Knowledge" }),
      ).toBeVisible();
      await expect(
        owner.page.getByRole("button", { name: "See details" }),
      ).toBeVisible();
      await expect(
        owner.page.getByRole("button", { name: "Copy link" }),
      ).toBeVisible();
    } else if (test.needs("surface.space_pages")) {
      await owner.page.goto(spaceUrl.href);
      await expect(owner.page.getByText("Secret Merger").first()).toBeVisible();
    }

    const missingUrl = at(web, `no-such-page-${randomUUID()}`);
    const missingResponse = await outsider.page.goto(missingUrl.href);
    await expectGenericPage(outsider.page);
    const missingText = (
      await outsider.page.locator("main").innerText()
    ).trim();

    const privateResponse = await outsider.page.goto(protectedUrl.href);
    await expectGenericPage(outsider.page);
    const privateText = (
      await outsider.page.locator("main").innerText()
    ).trim();

    expect(privateResponse?.status()).toBe(missingResponse?.status());
    expect(privateText).toBe(missingText);
    for (const secret of [
      "Secret Merger",
      "Secret policy",
      "Confidential merger policy",
      "removed this on",
      personAt(org, 0).username,
      loginOf(personAt(org, 0)),
      loginOf(personAt(org, 1)),
      "This is for another account",
      "You signed in as someone else",
    ]) {
      await expect(outsider.page.locator("main").getByText(secret)).toHaveCount(
        0,
      );
    }
  });

  await test.step("an unrelated request return omits wrong-account copy and email, while a matching held return shows it", async () => {
    const outsiderEmail = loginOf(personAt(org, 1));
    const unrelatedToken = `r-${randomUUID().replaceAll("-", "").slice(0, 12)}`;
    const unrelatedUrl = at(web, `r/${unrelatedToken}?resume=missing-key`);
    await outsider.page.goto(unrelatedUrl.href);
    await expectGenericPage(outsider.page);
    await expect(
      outsider.page.getByText("This is for another account"),
    ).toHaveCount(0);
    await expect(
      outsider.page.locator("main").getByText(outsiderEmail),
    ).toHaveCount(0);

    if (test.needs("surface.step_up") && test.needs("surface.short_links")) {
      const heldToken = `r-${randomUUID().replaceAll("-", "").slice(0, 12)}`;
      const resumeKey = randomUUID();
      await outsider.page.evaluate(
        ({ prefix, key, token }) => {
          window.sessionStorage.setItem(
            `${prefix}${key}`,
            JSON.stringify({
              action: "approveRule",
              key,
              token,
              namespaceId: "00000000-0000-0000-0000-000000000001",
              spaceId: "00000000-0000-0000-0000-000000000002",
              requestId: "00000000-0000-0000-0000-000000000003",
              viewerId: "00000000-0000-0000-0000-000000000099",
              approveKey: "held-key",
              proposal: "held-proposal",
              hash: "held-hash",
              shown: [],
              sent: false,
              made: Date.now(),
            }),
          );
        },
        {
          prefix: "lorebay:fresh-resume:",
          key: resumeKey,
          token: heldToken,
        },
      );
      await outsider.page.goto(
        at(web, `r/${heldToken}?resume=${resumeKey}`).href,
      );
      if (test.needs("surface.profile") && outsiderEmail.includes("@")) {
        await expect(
          outsider.page.getByRole("heading", {
            name: "This is for another account",
          }),
        ).toBeVisible();
        await expect(outsider.page.getByText(outsiderEmail)).toBeVisible();
        await expect(
          outsider.page.getByRole("button", { name: "Change account" }),
        ).toBeVisible();
      } else {
        await expect(
          outsider.page.getByRole("heading", {
            level: 1,
            name: "We can't open this page",
            exact: true,
          }),
        ).toBeVisible();
        await expect(
          outsider.page.getByText(
            "You signed in as someone else, so nothing was recorded.",
          ),
        ).toBeVisible();
      }
    }
  });
});
