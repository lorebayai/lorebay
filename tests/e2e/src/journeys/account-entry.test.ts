import { randomUUID } from "node:crypto";

import { test } from "../fixtures";
import {
  expectSignInRequired,
  needsAll,
  needsWithRefusals,
  signUpOffered,
} from "../flows";
import {
  EmailLinkPage,
  ForgotPasswordPage,
  SetupLinkPage,
  SignUpPage,
} from "../pages/account-entry";
import { SignInPage } from "../pages/sign-in";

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
    // TODO(#675): expect no "Forgot your password?" link and no form at its address.
    await test.step("a reset request where the account store offers none sends no link", async () => {
      await recovery.open();
      await recovery.request(email);
      await recovery.expectRefused();
    });
    return;
  }
  await test.step("the sign-in page links to Forgot password", async () => {
    await signInPage.open();
    await signInPage.openRecovery();
  });
  if (discovery.capabilities.flow_modes.recovery === "hosted") {
    await test.step("Forgot password hands off to the platform", async () => {
      await recovery.expectHandOff();
    });
  } else if (needsAll("flow_modes.recovery.run", "notifier_channels.email")) {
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
