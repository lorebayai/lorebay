import { expect, type Locator, type Page } from "@playwright/test";

import { at, isSignInFor, sameAddress } from "../address";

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
        name: "Create your Lorebay account",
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
            name: "This doesn’t exist or you don’t have access",
            exact: true,
          }),
        ),
    ).toBeVisible();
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
      this.page.getByRole("link", { name: "Sign in", exact: true }),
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

  async request(email: string): Promise<void> {
    await this.page.getByLabel("Email", { exact: true }).fill(email);
    await this.page
      .getByRole("button", { name: "Send the link", exact: true })
      .click();
  }

  async expectReceipt(): Promise<void> {
    await expect(this.receipt()).toBeVisible();
  }

  /** Expects a visible refusal and no receipt. */
  async expectRefused(): Promise<void> {
    await expect(accountAlert(this.page)).toBeVisible();
    await expect(this.receipt()).toHaveCount(0);
  }

  async expectHandOff(): Promise<void> {
    await expect(
      this.page.getByRole("button", { name: "Continue", exact: true }),
    ).toBeVisible();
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

  /** Expects one Confirm action, with the code gone from the address bar. */
  async expectConfirm(): Promise<void> {
    await expect(this.confirmButton()).toBeVisible();
    await expect(this.page).not.toHaveURL(/[?&]code=/);
  }

  /** Fills the name and password a hosted sign-up's link asks for. */
  async nameAccount(name: string, password: string): Promise<void> {
    await this.page.getByLabel("Name", { exact: true }).fill(name);
    await this.page.getByLabel("Password", { exact: true }).fill(password);
  }

  async confirm(): Promise<void> {
    await this.confirmButton().click();
  }

  async expectExpired(): Promise<void> {
    await expect(this.expired()).toBeVisible();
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
    return this.page.getByText("This link expired, or was used already", {
      exact: true,
    });
  }
}
