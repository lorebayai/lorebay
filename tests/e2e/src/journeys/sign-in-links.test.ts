import { randomUUID } from "node:crypto";

import { at, isSignInFor, sameAddress } from "../address";
import { listedCapabilities } from "../capabilities";
import { expect, test } from "../fixtures";
import {
  browserSignInNeeds,
  expectInboxOpens,
  inboxAddress,
  needsWithRefusals,
  openInbox,
  personAt,
  waitForStartPage,
} from "../flows";
import { SignInPage } from "../pages/sign-in";
import { loginOf } from "../target";

const linksOffTheServer = [
  "https://evil.example/x",
  "//evil.example/x",
  "/\\evil.example/x",
  "javascript:alert(1)",
];

test("web/account/accounts: Sign in from a link and land on it", async ({
  target,
  discovery,
  page,
  openContext,
}) => {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals({ discovery, page, org }, ...browserSignInNeeds))
  ) {
    return;
  }
  const person = personAt(org, 0);
  const web = discovery.bases.web;
  const link = inboxAddress(web, org.slug);
  const startsAtHome = listedCapabilities(discovery).has("surface.home");

  const expectStartFromSignIn = async (next?: string) => {
    // The start page can redirect after it first opens, so each sign-in starts in its own context.
    const context = await openContext();
    const attempt = await context.newPage();
    const signInPage = new SignInPage(attempt, web);
    await signInPage.open(next);
    await signInPage.submit(loginOf(person), person.password);
    await waitForStartPage(attempt, web);
    if (startsAtHome) {
      await openInbox(await context.newPage(), web, org.slug, org.name);
    }
  };

  await test.step("a link opened signed out goes through sign-in and lands on it", async () => {
    await page.goto(link.href);
    await page.waitForURL((url) => isSignInFor(url, web, link));
    await new SignInPage(page, web).submit(loginOf(person), person.password);
    await page.waitForURL((url) => sameAddress(url, link));
    await expectInboxOpens(page, web, org.name);
  });

  await test.step("the signed-in start address follows the released start surfaces", async () => {
    await page.goto(at(web, "").href);
    await waitForStartPage(page, web);
    const lost = randomUUID();
    await page.goto(at(web, `?lost=${lost}`).href);
    await waitForStartPage(page, web);
    await expect(page).toHaveURL(
      (url) =>
        url.searchParams.get("namespace") === person.username &&
        url.searchParams.get("notice") === "lost" &&
        url.searchParams.get("org") === lost,
    );
  });

  await test.step("a sign-in with no link lands on the start page", () =>
    expectStartFromSignIn());

  for (const next of linksOffTheServer) {
    await test.step(`a link off the server, ${next}, lands as no link does`, () =>
      expectStartFromSignIn(next));
  }
});
