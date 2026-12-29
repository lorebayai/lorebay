import { isSignInFor } from "../address";
import { test } from "../fixtures";
import {
  browserSignInNeeds,
  inboxAddress,
  needsWithRefusals,
  openInbox,
  personAt,
} from "../flows";
import { SignInPage } from "../pages/sign-in";
import { loginOf } from "../target";

test("web/account/accounts: Sign in again and end the session it replaces", async ({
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
  const inbox = inboxAddress(web, org.slug);
  const signInPage = new SignInPage(page, web);
  await signInPage.signIn(loginOf(person), person.password);
  const context = page.context();
  const oldSession = await openContext(await context.storageState());

  await test.step("a refused sign-in leaves the old session signed in", async () => {
    await signInPage.open(undefined, true);
    await signInPage.submit(loginOf(person), `not ${person.password}`);
    await signInPage.expectWrongCredentials();
    await openInbox(await oldSession.newPage(), web, org.slug, org.name);
  });

  await test.step("a new sign-in ends the session it replaces", async () => {
    await signInPage.open(undefined, true);
    await signInPage.submit(loginOf(person), person.password);
    await page.waitForURL((url) => !url.pathname.endsWith("/sign-in"));
    const oldTab = await oldSession.newPage();
    await oldTab.goto(inbox.href);
    await oldTab.waitForURL((url) => isSignInFor(url, web, inbox));
    await openInbox(await context.newPage(), web, org.slug, org.name);
  });
});
