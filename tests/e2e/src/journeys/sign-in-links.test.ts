import { at, isSignInFor, sameAddress } from "../address";
import { test } from "../fixtures";
import {
  browserSignInNeeds,
  expectInboxOpens,
  inboxAddress,
  needsWithRefusals,
  personAt,
  waitForStartPage,
} from "../flows";
import { SignInPage } from "../pages/sign-in";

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
}) => {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals({ discovery, page, org }, ...browserSignInNeeds))
  ) {
    return;
  }
  const person = personAt(org, 0);
  const web = discovery.bases.web;
  const signInPage = new SignInPage(page, web);
  const link = inboxAddress(web, org.slug);

  await test.step("a link opened signed out goes through sign-in and lands on it", async () => {
    await page.goto(link.href);
    await page.waitForURL((url) => isSignInFor(url, web, link));
    await signInPage.submit(person.username, person.password);
    await page.waitForURL((url) => sameAddress(url, link));
    await expectInboxOpens(page, web, org.name);
  });

  await test.step("a sign-in with no link lands on the start page", async () => {
    await page.context().clearCookies();
    await signInPage.open();
    await signInPage.submit(person.username, person.password);
    await waitForStartPage(page, web);
  });

  for (const next of linksOffTheServer) {
    await test.step(`a link off the server, ${next}, lands as no link does`, async () => {
      await page.context().clearCookies();
      const signIn = at(web, "sign-in");
      signIn.searchParams.set("next", next);
      await page.goto(signIn.href);
      await signInPage.submit(person.username, person.password);
      await waitForStartPage(page, web);
    });
  }
});
