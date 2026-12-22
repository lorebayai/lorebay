import { expect, type Page } from "@playwright/test";

import { at } from "../address";

/** Settings › Sign-in & security, where a person sees their ways to sign in and sessions. */
export class SecuritySettingsPage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  async open(): Promise<void> {
    await this.page.goto(at(this.web, "settings/security").href);
    await expect(
      this.page.getByRole("heading", {
        name: "Sign-in & security",
        exact: true,
      }),
    ).toBeVisible();
  }
}
