import { randomUUID } from "node:crypto";

import type { BrowserContext } from "@playwright/test";

import { at, isSignInFor } from "../address";
import { expect, test } from "../fixtures";
import {
  browserSignInNeeds,
  cliSignInNeeds,
  expectSignInRequired,
  needsAll,
  needsWithRefusals,
  personAt,
  signUpOffered,
  spaceWith,
} from "../flows";
import {
  EmailLinkPage,
  ForgotPasswordPage,
  SetupLinkPage,
  SignUpPage,
} from "../pages/account-entry";
import { expectGenericPage } from "../pages/notices";
import { SignInPage } from "../pages/sign-in";
import { loginOf } from "../target";

// The proxy renews a token only near its end, so the server goes on getting this one.
async function spoilSignIn(context: BrowserContext, web: string) {
  const { isSessionCookie } = await import("@lorebay/web/conformance");
  const cookies = (await context.cookies(web)).filter(({ name }) =>
    isSessionCookie(name),
  );
  expect(cookies).toHaveLength(1);
  const [cookie] = cookies;
  if (!cookie) return;
  const session = JSON.parse(
    Buffer.from(cookie.value, "base64url").toString(),
  ) as { accessToken: string };
  session.accessToken = session.accessToken.replace(/[^.]+$/u, (signature) =>
    "A".repeat(signature.length),
  );
  const value = Buffer.from(JSON.stringify(session)).toString("base64url");
  await context.addCookies([{ ...cookie, value }]);
}

test("web/account/accounts: Sign up only where this server lets people in", async ({
  discovery,
  page,
}) => {
  if (!(await needsWithRefusals({ discovery, page }, "surface.sign_in")))
    return;
  const web = discovery.bases.web;
  const signInPage = new SignInPage(page, web);
  const signUpPage = new SignUpPage(page, web);
  await signInPage.open();
  await signInPage.expectShown();
  if (signUpOffered(discovery)) {
    await test.step("the sign-in page links to Sign up, which offers account creation", async () => {
      await signInPage.openSignUp();
      await signUpPage.expectOffered(
        discovery.capabilities.flow_modes.sign_up === "hosted",
      );
    });
  } else {
    await test.step("the sign-in page offers no Sign up, and its address takes no sign-up", async () => {
      await signInPage.expectNoSignUp();
      await signUpPage.open();
      await signUpPage.expectClosed();
    });
  }
});

test("web/account/accounts: Ask for a password reset only where the account store offers it", async ({
  discovery,
  page,
}) => {
  if (!(await needsWithRefusals({ discovery, page }, "surface.sign_in")))
    return;
  const web = discovery.bases.web;
  const signInPage = new SignInPage(page, web);
  const recovery = new ForgotPasswordPage(page, web);
  const email = `nobody-${randomUUID()}@example.com`;
  if (!test.needs("surface.recovery")) {
    await test.step("the sign-in page offers no Forgot your password?", async () => {
      await signInPage.open();
      await signInPage.expectShown();
      await signInPage.expectNoRecovery();
    });
    return;
  }
  if (!test.needs("account.recovery")) {
    await test.step("the sign-in page offers no Forgot your password?, and its address is unknown", async () => {
      await signInPage.open();
      await signInPage.expectShown();
      await signInPage.expectNoRecovery();
      await recovery.open();
      await expectGenericPage(page);
    });
    return;
  }
  await test.step("the sign-in page links to Forgot password", async () => {
    await signInPage.open();
    await signInPage.openRecovery();
  });
  if (
    discovery.capabilities.flow_modes.recovery === "hosted" ||
    needsAll("flow_modes.recovery.run", "notifier_channels.email")
  ) {
    await test.step("a reset request for an unknown address shows the receipt", async () => {
      await recovery.request(email);
      await recovery.expectReceipt();
    });
  } else {
    await test.step("without email delivery, a reset request is refused without a receipt", async () => {
      await recovery.request(email);
      await recovery.expectRefused();
    });
  }
});

test("web/account/accounts: Act on an emailed link only after Confirm", async ({
  discovery,
  page,
}) => {
  if (!(await needsWithRefusals({ discovery, page }, "surface.sign_in")))
    return;
  const web = discovery.bases.web;
  const link = new EmailLinkPage(page, web);
  const hosted = discovery.capabilities.flow_modes.sign_up === "hosted";

  await test.step("an emailed link's page asks to Confirm and drops the code from the address", async () => {
    await link.open(
      "sign_up",
      randomUUID(),
      hosted ? "nobody@example.com" : undefined,
    );
    await link.expectConfirm();
    if (hosted) await link.nameAccount("Elena Ortiz", randomUUID());
  });

  await test.step("confirming an unknown code is refused and signs no one in", async () => {
    await link.confirm();
    if (
      needsAll(
        "surface.sign_up",
        "sign_up",
        "flow_modes.sign_up.run",
        "notifier_channels.email",
      )
    ) {
      await link.expectExpired();
    } else {
      await link.expectRefused();
    }
    await expectSignInRequired(page, web);
  });
});

test("web/account/accounts: An unknown setup link code is refused on its page", async ({
  discovery,
  page,
}) => {
  if (!(await needsWithRefusals({ discovery, page }, "surface.sign_in")))
    return;
  const setupLink = new SetupLinkPage(page, discovery.bases.web);
  await setupLink.open(randomUUID());
  await setupLink.expectRefused();
});

test("web/account/accounts: Open an old link with a sign-in the server refuses", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...browserSignInNeeds,
      ...cliSignInNeeds,
      "surface.short_links",
      "surface.space_pages",
    ))
  )
    return;
  const web = discovery.bases.web;
  const person = personAt(org, 0);
  const name = `Old links ${randomUUID().slice(0, 8)}`;
  const space = await spaceWith(await signIn(org, person), name);
  const signInPage = new SignInPage(page, web);
  await signInPage.signIn(loginOf(person), person.password);
  await spoilSignIn(page.context(), web);

  await test.step("an old space link leads to sign-in and then to the space", async () => {
    const link = new URL(space.short_link);
    await page.goto(link.href);
    await page.waitForURL((url) => isSignInFor(url, web, link));
    await signInPage.submit(loginOf(person), person.password);
    await page.waitForURL(at(web, `${org.slug}/${space.slug}`).href);
    await expect(
      page.getByRole("navigation", { name: `${name} sections` }),
    ).toBeVisible();
  });

  await test.step("a link to something that is gone says so", async () => {
    await page.goto(at(web, `s/${randomUUID()}`).href);
    await expectGenericPage(page);
  });
});
