import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { isSignInFor } from "../address";
import { cliFor, logIn } from "../cli";
import { cliSetup, expect, test } from "../fixtures";
import {
  agentNeeds,
  browserSignInNeeds,
  cliItems,
  cliSignInNeeds,
  inboxAddress,
  needsAll,
  needsWithRefusals,
  openInbox,
  personAt,
  toolRecord,
} from "../flows";
import { CliCodePage } from "../pages/cli-code";
import { Shell } from "../pages/shell";
import { SignInPage } from "../pages/sign-in";
import { loginOf } from "../target";

test("web/account/accounts: Sign this browser out and keep my other sign-ins", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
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
  const codePageNeeds = needsAll(...cliSignInNeeds);
  const cliReads = needsAll(...cliSignInNeeds, "surface.web_api");
  const other = await signIn(org, person);
  if (cliReads) cliItems(await other.cli.run("space", "list"));
  const agent = needsAll(...agentNeeds)
    ? await connect(org, person, "Sign-out agent")
    : undefined;
  await new SignInPage(page, web).signIn(loginOf(person), person.password);
  const context = page.context();
  const thisBrowserBefore = await openContext(await context.storageState());
  const { deviceCookie, isSessionCookie, tenantCookie } =
    await import("@lorebay/web/conformance");
  // The start page can still redirect after sign-in, so open the Inbox in another tab.
  const inboxTab = await context.newPage();

  const signOut = () =>
    test.step("signing out from the avatar menu ends this browser's sign-in", async () => {
      await openInbox(inboxTab, web, org.slug, org.name);
      await new Shell(inboxTab, web).signOut();
      const names = (await context.cookies(web)).map(({ name }) => name);
      expect(names.filter(isSessionCookie)).toEqual([]);
      expect(names).not.toContain(tenantCookie);
      expect(names).toContain(deviceCookie);
      const signedOutTab = await context.newPage();
      await signedOutTab.goto(inbox.href);
      await signedOutTab.waitForURL((url) => isSignInFor(url, web, inbox));
    });

  if (codePageNeeds) {
    const home = await mkdtemp(join(tmpdir(), "lorebay-e2e-cli-"));
    try {
      await logIn(cliSetup(target, home), web, async (code) => {
        const codeTab = await thisBrowserBefore.newPage();
        await codeTab.clock.install();
        const codePage = new CliCodePage(codeTab, web);
        await codePage.open(code);
        await signOut();
        await test.step("an open code page returns to sign-in when its browser session ends", async () => {
          const codeAddress = codePage.address(code);
          await codeTab.clock.fastForward(30_000);
          await codeTab.waitForURL((url) => isSignInFor(url, web, codeAddress));
          await new SignInPage(codeTab, web).submit(
            loginOf(person),
            person.password,
          );
          await codeTab.waitForURL(
            (url) =>
              url.origin === codeAddress.origin &&
              url.pathname === codeAddress.pathname,
          );
          await codePage.ready();
          await codePage.submit(org.name);
          await codePage.expectConfirmed();
        });
      });
      if (cliReads) {
        cliItems(await cliFor(cliSetup(target, home)).run("space", "list"));
      }
    } finally {
      await rm(home, { recursive: true, force: true });
    }
  } else {
    await signOut();
    const endedTab = await thisBrowserBefore.newPage();
    await endedTab.goto(inbox.href);
    await endedTab.waitForURL((url) => isSignInFor(url, web, inbox));
  }

  await test.step("my other browser, my CLI and my agent stay signed in", async () => {
    await openInbox(other.page, web, org.slug, org.name);
    if (cliReads) cliItems(await other.cli.run("space", "list"));
    if (agent) toolRecord(await agent.call("get_session_start"));
  });
});
