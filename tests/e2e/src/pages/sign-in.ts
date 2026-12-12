import { expect, type Page } from "@playwright/test";

import { at } from "../address";

/** The shared sign-in page, which takes a username or an email and a password. */
export class SignInPage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  async open(): Promise<void> {
    await this.page.goto(at(this.web, "sign-in").href);
  }

  async submit(login: string, password: string): Promise<void> {
    await this.page
      .getByLabel("Username or email", { exact: true })
      .fill(login);
    await this.page.getByLabel("Password", { exact: true }).fill(password);
    await this.page
      .getByRole("button", { name: "Sign in", exact: true })
      .click();
  }

  /** Signs in and waits until the page leaves sign-in. */
  async signIn(login: string, password: string): Promise<void> {
    await this.open();
    await this.submit(login, password);
    await this.page.waitForURL((url) => !url.pathname.endsWith("/sign-in"));
  }

  async expectWrongCredentials(): Promise<void> {
    await expect(
      this.page.getByText("That username and password don't match.", {
        exact: true,
      }),
    ).toBeVisible();
    await expect(this.page).toHaveURL(/\/sign-in(\?|$)/);
  }
}
