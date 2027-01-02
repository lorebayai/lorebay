import { randomUUID } from "node:crypto";

import type { Discovery } from "@lorebay/web/api";
import type {
  BrowserContext,
  BrowserContextOptions,
  Page,
} from "@playwright/test";

import { expect, test } from "../fixtures";
import {
  expectDocumentPost,
  expectSignInRequired,
  hostedEmailSignUpOffered,
  markAbsent,
  needsAll,
  needsWithRefusals,
  personAt,
  signUpOffered,
} from "../flows";
import { MailboxReader } from "../mailbox";
import {
  EmailLinkPage,
  ForgotPasswordPage,
  NewPasswordPage,
  SetupLinkPage,
  SignUpPage,
} from "../pages/account-entry";
import { expectGenericPage, expectLinkNotice } from "../pages/notices";
import { ProfileSettingsPage } from "../pages/profile-settings";
import { Shell } from "../pages/shell";
import { SignInPage } from "../pages/sign-in";
import { loginOf, type Target } from "../target";

type OpenContext = (
  storageState?: Awaited<ReturnType<BrowserContext["storageState"]>>,
  options?: BrowserContextOptions,
) => Promise<BrowserContext>;

async function checkUnavailableSignUp(
  discovery: Discovery,
  page: Page,
  signInPage: SignInPage,
  signUpPage: SignUpPage,
): Promise<"run" | "hosted" | undefined> {
  if (!signUpOffered(discovery)) {
    await test.step("the sign-in page offers no Sign up, and its address takes no sign-up", async () => {
      await signInPage.expectNoSignUp();
      await signUpPage.open();
      await signUpPage.expectClosed();
    });
    return undefined;
  }
  const mode = discovery.capabilities.flow_modes.sign_up;
  if (mode === "hosted" && !hostedEmailSignUpOffered(discovery)) {
    const hasProviders =
      discovery.capabilities.sign_in_methods.oidc.length > 0 &&
      needsAll("surface.social_sign_in");
    if (hasProviders) {
      await signInPage.openSignUp();
      await signUpPage.expectEmailFormUnavailable();
    } else {
      await signInPage.expectNoSignUp();
      await signUpPage.open();
      await expectLinkNotice(page);
    }
    return undefined;
  }
  if (mode === "run" && !test.needs("notifier_channels.email")) {
    await signInPage.openSignUp();
    await signUpPage.expectOffered(false);
    if (discovery.capabilities.sign_up === "open") {
      await signUpPage.submitSignUp({
        hosted: false,
        email: `no-mail-${randomUUID()}@example.com`,
        name: "Elena Ortiz",
        password: `orchard-lantern-${randomUUID().slice(0, 8)}`,
        username: `elena-${randomUUID().slice(0, 8)}`,
      });
      await signUpPage.expectRefused();
    }
    return undefined;
  }
  if (mode !== "run" && mode !== "hosted") {
    markAbsent("flow_modes.sign_up");
    await signUpPage.open();
    await signUpPage.expectClosed();
    return undefined;
  }
  return mode;
}

async function completeNoJsSignUp(
  openContext: OpenContext,
  discovery: Discovery,
  mode: "run" | "hosted",
  target: Target,
  email: string,
  name: string,
  password: string,
): Promise<void> {
  const web = discovery.bases.web;
  const hosted = mode === "hosted";
  const noJsPage = await (
    await openContext(undefined, { javaScriptEnabled: false })
  ).newPage();
  const signInPage = new SignInPage(noJsPage, web);
  const signUpPage = new SignUpPage(noJsPage, web);
  await signInPage.open();
  await signInPage.expectShown();
  await signInPage.openSignUp();
  await signUpPage.expectOffered(hosted);
  await signUpPage.submitSignUp(
    {
      hosted,
      email,
      name,
      password,
      username: `elena-${randomUUID().slice(0, 8)}`,
      timeZone: "UTC",
    },
    true,
  );
  const receipt = await signUpPage.expectReceipt(email);
  if (!target.mailbox) {
    markAbsent("target.mailbox");
    return;
  }

  const { url } = await new MailboxReader(
    target.mailbox.url,
  ).waitForConfirmLink(email, "sign_up");
  await noJsPage.goto(url);
  const linkPage = new EmailLinkPage(noJsPage, web);
  await linkPage.expectConfirmVisible();
  if (hosted) await linkPage.nameAccount(name, password);
  await linkPage.confirm(true);
  await noJsPage.waitForURL(
    (current) => !current.pathname.endsWith("/auth/confirm"),
  );
  if (new URL(noJsPage.url()).pathname.endsWith("/sign-in/username")) {
    await expectDocumentPost(noJsPage, () =>
      noJsPage.getByRole("button", { name: "Confirm", exact: true }).click(),
    );
    await noJsPage.waitForURL(
      (current) => !current.pathname.endsWith("/sign-in/username"),
    );
  }
  await new Shell(noJsPage, web).expectLoaded();

  const dupPage = await (
    await openContext(undefined, { javaScriptEnabled: false })
  ).newPage();
  const dupSignUp = new SignUpPage(dupPage, web);
  await dupSignUp.open();
  await dupSignUp.submitSignUp(
    {
      hosted,
      email,
      name: "Other Person",
      password: `${password}-other`,
      username: `other-${randomUUID().slice(0, 8)}`,
      timeZone: "UTC",
    },
    true,
  );
  expect(await dupSignUp.expectReceipt(email)).toBe(receipt);

  const originalPage = await (await openContext()).newPage();
  const originalSignIn = new SignInPage(originalPage, web);
  const hasPassword = test.needs("sign_in_methods.password");
  if (hasPassword) {
    await originalSignIn.signIn(email, password);
  } else {
    await originalSignIn.open();
    await originalSignIn.expectPasswordUnavailable();
  }
  if (discovery.surfaces.includes("profile")) {
    const profile = new ProfileSettingsPage(
      hasPassword ? originalPage : noJsPage,
      web,
    );
    await profile.open();
    await profile.expectDetails({ name, email });
  }

  const usedPage = await (await openContext()).newPage();
  await usedPage.goto(url);
  const usedLink = new EmailLinkPage(usedPage, web);
  await usedLink.expectConfirm();
  if (hosted) await usedLink.nameAccount(name, password);
  await usedLink.confirm();
  await usedLink.expectEnded(hosted ? "sign-up" : "sign-in");
}

async function resolveKnownEmail(
  page: Page,
  web: string,
  login: string,
  hasProfile: boolean,
): Promise<string> {
  if (login.includes("@")) return login;
  if (hasProfile) {
    const profile = new ProfileSettingsPage(page, web);
    await profile.open();
    const email = await profile.readEmail();
    if (email) return email;
  }
  throw new Error(`Recovery journey needs an email address for ${login}`);
}

function readResendCooldownMs(target: Target): number {
  const cooldown = target.facts.resendCooldownMs;
  if (cooldown === undefined || !Number.isFinite(cooldown) || cooldown < 0) {
    throw new Error(
      "target.facts.resendCooldownMs must be a finite non-negative number when recovery delivery and target.mailbox are present",
    );
  }
  return cooldown;
}

async function runPasswordResetWalk(
  target: Target,
  discovery: Discovery,
  openContext: OpenContext,
  mode: "run" | "hosted",
  defaultTimeout: number,
): Promise<void> {
  const org = await target.makeOrg(1);
  const person = personAt(org, 0);
  const web = org.web ?? discovery.bases.web;
  const login = loginOf(person);
  const retainedCtx = await openContext();
  const retainedPage = await retainedCtx.newPage();
  await new SignInPage(retainedPage, web).signIn(login, person.password);
  const knownEmail = await resolveKnownEmail(
    retainedPage,
    web,
    login,
    discovery.surfaces.includes("profile"),
  );
  const mailbox = target.mailbox
    ? new MailboxReader(target.mailbox.url)
    : undefined;
  let resendCooldownMs = 0;
  if (mailbox) {
    resendCooldownMs = readResendCooldownMs(target);
    if (defaultTimeout > 0 && resendCooldownMs + 60_000 > defaultTimeout) {
      test.setTimeout(resendCooldownMs + defaultTimeout);
    }
    await mailbox.ignoreExisting(knownEmail);
  }

  const noJsOut = await (
    await openContext(undefined, { javaScriptEnabled: false })
  ).newPage();
  const noJsIn = await (
    await openContext(await retainedCtx.storageState(), {
      javaScriptEnabled: false,
    })
  ).newPage();
  const outRecovery = new ForgotPasswordPage(noJsOut, web);
  const inRecovery = new ForgotPasswordPage(noJsIn, web);

  await outRecovery.open();
  await outRecovery.request(`nobody-${randomUUID()}@example.com`, true);
  await outRecovery.expectReceipt();
  await inRecovery.open();
  await inRecovery.request(`nobody-${randomUUID()}@example.com`, true);
  await inRecovery.expectReceipt();
  if (!mailbox) {
    await inRecovery.open();
    await inRecovery.request(knownEmail, true);
    await inRecovery.expectReceipt();
    await outRecovery.open();
    await outRecovery.request(knownEmail, true);
    await outRecovery.expectReceipt();
    markAbsent("target.mailbox");
    return;
  }

  await inRecovery.open();
  await inRecovery.request(knownEmail, true);
  await inRecovery.expectReceipt();
  const receiptAt = Date.now();
  const first = await mailbox.waitForConfirmLink(knownEmail, "recovery");
  await expect
    .poll(() => Date.now(), {
      timeout: Math.max(resendCooldownMs + 10_000, 30_000),
    })
    .toBeGreaterThanOrEqual(receiptAt + resendCooldownMs);
  await mailbox.ignoreExisting(knownEmail);
  await inRecovery.resend(true);
  const second = await mailbox.waitForConfirmLink(knownEmail, "recovery");
  expect(second.messageId).not.toBe(first.messageId);

  await noJsOut.goto(second.url);
  if (mode === "run") {
    const confirmLink = new EmailLinkPage(noJsOut, web);
    await confirmLink.expectConfirmVisible();
    await confirmLink.confirm(true);
    await noJsOut.waitForURL((url) =>
      url.pathname.endsWith("/forgot-password/new-password"),
    );
  }
  const newPassword = `${person.password}-reset`;
  const resetPage = new NewPasswordPage(noJsOut);
  await resetPage.save(newPassword, true);
  await resetPage.expectSaved();

  const verifyPage = await (await openContext()).newPage();
  const verifySignIn = new SignInPage(verifyPage, web);
  await verifySignIn.open();
  await verifySignIn.submit(login, person.password);
  await verifySignIn.expectWrongCredentials();
  await verifySignIn.signIn(login, newPassword);
  await expectSignInRequired(await retainedCtx.newPage(), web);

  const signedOutRecovery = new ForgotPasswordPage(
    await (
      await openContext(undefined, { javaScriptEnabled: false })
    ).newPage(),
    web,
  );
  await signedOutRecovery.open();
  await signedOutRecovery.request(knownEmail, true);
  await signedOutRecovery.expectReceipt();
}

test("web/account/accounts: Sign up only where this server lets people in", async ({
  target,
  discovery,
  page,
  openContext,
}) => {
  if (!(await needsWithRefusals({ discovery, page }, "surface.sign_in")))
    return;
  const web = discovery.bases.web;
  const signInPage = new SignInPage(page, web);
  const signUpPage = new SignUpPage(page, web);
  await signInPage.open();
  await signInPage.expectShown();
  const mode = await checkUnavailableSignUp(
    discovery,
    page,
    signInPage,
    signUpPage,
  );
  if (!mode) return;

  const email = `signup-${randomUUID()}@example.com`;
  if (discovery.capabilities.sign_up === "allowlist") {
    if (!target.allowSignUpAddress) {
      await signInPage.openSignUp();
      await signUpPage.expectOffered(mode === "hosted");
      markAbsent("target.allowSignUpAddress");
      if (!target.mailbox) markAbsent("target.mailbox");
      return;
    }
    await target.allowSignUpAddress(email);
  }
  await completeNoJsSignUp(
    openContext,
    discovery,
    mode,
    target,
    email,
    "Elena Ortiz",
    `orchard-lantern-${randomUUID().slice(0, 8)}`,
  );
});

test("web/account/accounts: Ask for a password reset only where the account store offers it", async ({
  target,
  discovery,
  page,
  openContext,
}, testInfo) => {
  if (!(await needsWithRefusals({ discovery, page }, "surface.sign_in")))
    return;
  const web = discovery.bases.web;
  const signInPage = new SignInPage(page, web);
  const recovery = new ForgotPasswordPage(page, web);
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
  const mode = discovery.capabilities.flow_modes.recovery;
  if (mode === "run" && !test.needs("notifier_channels.email")) {
    await signInPage.open();
    await signInPage.openRecovery();
    await recovery.request(`nobody-${randomUUID()}@example.com`);
    await recovery.expectRefused();
    return;
  }
  if (mode !== "hosted" && mode !== "run") {
    markAbsent("flow_modes.recovery");
    await recovery.open();
    await expectGenericPage(page);
    return;
  }
  if (!test.needs("sign_in_methods.password")) {
    await signInPage.open();
    await signInPage.openRecovery();
    await recovery.request(`nobody-${randomUUID()}@example.com`);
    await recovery.expectReceipt();
    return;
  }
  await runPasswordResetWalk(
    target,
    discovery,
    openContext,
    mode,
    testInfo.timeout,
  );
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
