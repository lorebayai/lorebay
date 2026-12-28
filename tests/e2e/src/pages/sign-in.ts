import { expect, type Page } from "@playwright/test";

import { at, isSignInFor } from "../address";
import { Shell } from "./shell";

/** The shared sign-in page, which takes a password and an email or, on some servers, a username. */
export class SignInPage {
  private submittedIdentifier: "email" | "username" = "username";

  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  async open(next?: string, fresh = false): Promise<void> {
    const address = at(this.web, "sign-in");
    if (next !== undefined) address.searchParams.set("next", next);
    if (fresh) address.searchParams.set("fresh", "1");
    await this.page.goto(address.href);
  }

  /** Opens a protected address signed out and expects sign-in to keep that destination. */
  async expectRedirectFrom(address: URL): Promise<void> {
    await this.page.goto(address.href);
    await this.page.waitForURL((url) => isSignInFor(url, this.web, address));
  }

  async submit(login: string, password: string): Promise<void> {
    await this.page.getByLabel(/^(Username or email|Email)$/).fill(login);
    await this.page.getByLabel("Password", { exact: true }).fill(password);
    await this.page
      .getByRole("button", { name: "Sign in", exact: true })
      .click();
    this.submittedIdentifier = login.includes("@") ? "email" : "username";
  }

  /** Signs in, confirming a suggested username if asked, and waits for the signed-in page. */
  async signIn(login: string, password: string): Promise<void> {
    await this.open();
    await this.submit(login, password);
    await this.page.waitForURL((url) => !url.pathname.endsWith("/sign-in"));
    if (new URL(this.page.url()).pathname.endsWith("/sign-in/username")) {
      await this.page
        .getByRole("button", { name: "Confirm", exact: true })
        .click();
      await this.page.waitForURL(
        (url) => !url.pathname.endsWith("/sign-in/username"),
      );
    }
    // The address leaves sign-in before the new document loads, which would abort a `goto`.
    await new Shell(this.page, this.web).expectLoaded();
  }

  async expectWrongCredentials(): Promise<void> {
    await expect(
      this.page.getByText(
        `That ${this.submittedIdentifier} and password don't match.`,
        { exact: true },
      ),
    ).toBeVisible();
    await expect(this.page).toHaveURL(/\/sign-in(\?|$)/);
  }

  async expectPasswordUnavailable(): Promise<void> {
    await this.expectShown();
    await expect(this.page.getByLabel("Password", { exact: true })).toHaveCount(
      0,
    );
  }

  /** Expects the sign-in page as it opens with no link to return to. */
  async expectShown(): Promise<void> {
    await expect(
      this.page.getByRole("heading", {
        name: "Sign in to Lorebay",
        exact: true,
      }),
    ).toBeVisible();
  }

  async openSignUp(): Promise<void> {
    await this.signUpLink().click();
  }

  async expectNoSignUp(): Promise<void> {
    await expect(this.signUpLink()).toHaveCount(0);
  }

  async openRecovery(): Promise<void> {
    await this.recoveryLink().click();
  }

  async expectNoRecovery(): Promise<void> {
    await expect(this.recoveryLink()).toHaveCount(0);
  }

  private signUpLink() {
    return this.page.getByRole("link", { name: "Sign up", exact: true });
  }

  private recoveryLink() {
    return this.page.getByRole("link", {
      name: "Forgot your password?",
      exact: true,
    });
  }
}
