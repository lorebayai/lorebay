import { expect, type Locator, type Page } from "@playwright/test";

import { at, isSignInFor, sameAddress } from "../address";
import { expectDocumentPost } from "../flows";

// Next's route announcer is an alert too, and can be empty.
function accountAlert(page: Page): Locator {
  return page
    .locator('[role="alert"]:not(#__next-route-announcer__)')
    .filter({ hasText: /\S/ });
}

/** The sign-up page. */
export class SignUpPage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  async open(): Promise<void> {
    await this.page.goto(at(this.web, "sign-up").href);
  }

  /** Expects the page to take a new account through its form, by the address alone where the account store runs sign-up. */
  async expectOffered(hosted: boolean): Promise<void> {
    await expect(
      this.page.getByRole("heading", {
        name: "Create your account",
        exact: true,
      }),
    ).toBeVisible();
    await expect(this.createAccount()).toBeVisible();
    for (const label of hosted ? ["Email"] : ["Name", "Email", "Password"]) {
      await expect(this.page.getByLabel(label, { exact: true })).toBeVisible();
    }
  }

  /** Expects the page, rendered on the server, to take no sign-up. */
  async expectClosed(): Promise<void> {
    const address = at(this.web, "sign-up");
    await expect(this.createAccount()).toHaveCount(0);
    if (isSignInFor(new URL(this.page.url()), this.web, address)) {
      await expect(
        this.page.getByRole("heading", {
          name: "Sign in to open this link",
          exact: true,
        }),
      ).toBeVisible();
      return;
    }
    await this.page.waitForURL((url) => sameAddress(url, address));
    await expect(this.page.getByLabel("Email", { exact: true })).toHaveCount(0);
    await expect(
      this.page
        .getByText(
          "Sign-up on this server is open only to people its admins let in.",
          { exact: true },
        )
        .or(
          this.page.getByRole("heading", {
            level: 1,
            name: "We can't open this page",
            exact: true,
          }),
        ),
    ).toBeVisible();
  }

  /** Expects the sign-up page to omit email sign-up while keeping any offered provider buttons. */
  async expectEmailFormUnavailable(expectProviders: boolean): Promise<void> {
    await expect(
      this.page.getByRole("heading", {
        name: "Create your account",
        exact: true,
      }),
    ).toBeVisible();
    await expect(this.createAccount()).toHaveCount(0);
    await expect(this.page.getByLabel("Email", { exact: true })).toHaveCount(0);
    if (expectProviders) {
      await expect(
        this.page.getByRole("button", { name: /^Continue with /u }).first(),
      ).toBeVisible();
    }
  }

  async submitSignUp(
    details: {
      readonly hosted: boolean;
      readonly email: string;
      readonly name?: string;
      readonly password?: string;
      readonly username?: string;
      readonly timeZone?: string;
    },
    documentPost = false,
  ): Promise<void> {
    await this.page.getByLabel("Email", { exact: true }).fill(details.email);
    if (!details.hosted) {
      await this.page
        .getByLabel("Name", { exact: true })
        .fill(details.name ?? "Elena Ortiz");
      await this.page
        .getByLabel("Password", { exact: true })
        .fill(details.password ?? "");
      await this.page
        .getByLabel("Username", { exact: true })
        .fill(details.username ?? "");
      const zone = this.page.getByLabel("Time zone", { exact: true });
      if (await zone.isVisible()) {
        await zone.fill(details.timeZone ?? "UTC");
      }
    }
    const submit = () => this.createAccount().click();
    if (documentPost) await expectDocumentPost(this.page, submit);
    else await submit();
  }

  async expectReceipt(email: string): Promise<string> {
    const heading = this.page.getByRole("heading", {
      name: "Check your email",
      exact: true,
    });
    const sentTo = this.page.getByText(`We sent a link to ${email}.`, {
      exact: true,
    });
    const openAny = this.page.getByText("Open it on any device.", {
      exact: true,
    });
    await expect(heading).toBeVisible();
    await expect(sentTo).toBeVisible();
    await expect(openAny).toBeVisible();
    return [
      await heading.innerText(),
      await sentTo.innerText(),
      await openAny.innerText(),
    ].join("\n");
  }

  async expectRefused(): Promise<void> {
    await expect(accountAlert(this.page)).toBeVisible();
    await expect(
      this.page.getByRole("heading", {
        name: "Check your email",
        exact: true,
      }),
    ).toHaveCount(0);
  }

  private createAccount() {
    return this.page.getByRole("button", {
      name: "Create account",
      exact: true,
    });
  }
}

/** The page an emailed setup link opens. */
export class SetupLinkPage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  async open(code: string): Promise<void> {
    const query = new URLSearchParams({ code }).toString();
    const response = await this.page.goto(
      at(this.web, `sign-in/setup?${query}`).href,
    );
    expect(response?.status()).toBe(200);
  }

  /** Expects a refusal with the way on to sign-in. */
  async expectRefused(): Promise<void> {
    // Discovery doesn't say whether a server gives setup links, so either refusal is right.
    await expect(
      this.page.getByRole("heading", {
        name: /^(This setup link has ended|Setup links are unavailable)$/u,
      }),
    ).toBeVisible();
    await expect(
      this.page.getByRole("link", { name: "Go to sign in", exact: true }),
    ).toBeVisible();
  }
}

/** Forgot password, which takes an address and answers the same whether or not an account uses it. */
export class ForgotPasswordPage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  async open(): Promise<void> {
    await this.page.goto(at(this.web, "forgot-password").href);
  }

  async request(email: string, documentPost = false): Promise<void> {
    await this.page.getByLabel("Email", { exact: true }).fill(email);
    const submit = () =>
      this.page
        .getByRole("button", { name: "Send the link", exact: true })
        .click();
    if (documentPost) await expectDocumentPost(this.page, submit);
    else await submit();
  }

  async resend(documentPost = false): Promise<void> {
    const submit = () =>
      this.page
        .getByRole("button", { name: "Send it again", exact: true })
        .click();
    if (documentPost) await expectDocumentPost(this.page, submit);
    else await submit();
    await expect(
      this.page.getByText("Sent again", { exact: true }).first(),
    ).toBeVisible();
  }

  async expectReceipt(): Promise<void> {
    await expect(this.receipt()).toBeVisible();
  }

  /** Expects a visible refusal and no receipt. */
  async expectRefused(): Promise<void> {
    await expect(accountAlert(this.page)).toBeVisible();
    await expect(this.receipt()).toHaveCount(0);
  }

  private receipt() {
    return this.page.getByText(
      "If an account uses that address, a link is on its way.",
      { exact: true },
    );
  }
}

/** The page an emailed link opens, which acts only on Confirm. */
export class EmailLinkPage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  async open(kind: string, code: string, email?: string): Promise<void> {
    const query = new URLSearchParams({
      kind,
      code,
      ...(email !== undefined && { email }),
    }).toString();
    await this.page.goto(at(this.web, `auth/confirm?${query}`).href);
  }

  /** Expects one Confirm action without requiring scripts to strip the code from the address bar. */
  async expectConfirmVisible(): Promise<void> {
    await expect(this.confirmButton()).toBeVisible();
  }

  /** Expects one Confirm action, with the code gone from the address bar. */
  async expectConfirm(): Promise<void> {
    await this.expectConfirmVisible();
    await expect(this.page).not.toHaveURL(/[?&]code=/);
  }

  /** Fills the name and password a hosted sign-up's link asks for. */
  async nameAccount(name: string, password: string): Promise<void> {
    await this.page.getByLabel("Name", { exact: true }).fill(name);
    await this.page.getByLabel("Password", { exact: true }).fill(password);
  }

  async confirm(documentPost = false): Promise<void> {
    const submit = () => this.confirmButton().click();
    if (documentPost) await expectDocumentPost(this.page, submit);
    else await submit();
  }

  async expectExpired(): Promise<void> {
    await expect(this.expired()).toBeVisible();
  }

  /** Expects the ended-link page copy and optionally follows Send a new link to `newLinkPath`. */
  async expectEnded(newLinkPath?: string): Promise<void> {
    await this.expectExpired();
    await expect(
      this.page.getByText("It works once, for a short time.", { exact: true }),
    ).toBeVisible();
    const sendNew = this.page.getByRole("link", {
      name: "Send a new link",
      exact: true,
    });
    await expect(sendNew).toBeVisible();
    if (newLinkPath !== undefined) {
      await sendNew.click();
      await this.page.waitForURL((url) =>
        sameAddress(url, at(this.web, newLinkPath)),
      );
    }
  }

  /** Waits for an email-change confirmation outcome and reports whether the other address still needs confirmation. */
  async expectEmailChangeOtherPending(): Promise<boolean> {
    const otherPending = this.page.getByText(
      "Confirmed. Now open the link we sent to your other email address.",
      { exact: true },
    );
    const saved = this.page.getByText("Your new email address is saved.", {
      exact: true,
    });
    await expect(otherPending.or(saved).first()).toBeVisible();
    return (await otherPending.count()) > 0;
  }

  /** Expects the page to refuse: the expired-link page, or a refusal alert where the server takes no such link. */
  async expectRefused(): Promise<void> {
    await expect(
      accountAlert(this.page).or(this.expired()).first(),
    ).toBeVisible();
  }

  private confirmButton() {
    return this.page.getByRole("button", { name: "Confirm", exact: true });
  }

  private expired() {
    return this.page.getByText("This link has ended", {
      exact: true,
    });
  }
}

/** The password-reset form reached from an emailed recovery link. */
export class NewPasswordPage {
  constructor(private readonly page: Page) {}

  async save(password: string, documentPost = false): Promise<void> {
    await this.page.getByLabel("New password", { exact: true }).fill(password);
    await this.page
      .getByLabel("Confirm new password", { exact: true })
      .fill(password);
    const submit = () =>
      this.page
        .getByRole("button", { name: "Save password", exact: true })
        .click();
    if (documentPost) await expectDocumentPost(this.page, submit);
    else await submit();
  }

  async expectSaved(): Promise<void> {
    await expect(
      this.page.getByRole("heading", {
        name: "Your password is saved",
        exact: true,
      }),
    ).toBeVisible();
  }
}
