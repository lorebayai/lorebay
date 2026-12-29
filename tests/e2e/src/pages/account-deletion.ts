import { expect, type Page } from "@playwright/test";

/** The focused account-deletion page opened from the CLI. */
export class AccountDeletionPage {
  constructor(private readonly page: Page) {}

  async open(link: string): Promise<void> {
    await this.page.goto(link);
    await expect(
      this.page.getByRole("heading", {
        name: "Delete your account?",
        exact: true,
      }),
    ).toBeVisible();
  }

  async openDetails(): Promise<void> {
    await this.page
      .getByRole("button", { name: "See what changes", exact: true })
      .click();
  }

  async confirm(value: string): Promise<void> {
    await this.page.getByLabel(/^Type your (email|username)/u).fill(value);
    await this.page
      .getByRole("button", { name: "Delete account", exact: true })
      .click();
  }

  async expectRefusal(sentence: string): Promise<void> {
    await expect(
      this.page.getByRole("alert").filter({ hasText: sentence }),
    ).toBeVisible();
  }
}
