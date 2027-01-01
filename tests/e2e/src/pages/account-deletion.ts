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

  async expectSummary(): Promise<void> {
    await expect(
      this.page.getByText("Past work stays. Profile, sign-ins and tokens end."),
    ).toBeVisible();
  }

  async confirm(value: string): Promise<void> {
    await this.page.getByLabel(/^Type /u).fill(value);
    await this.page
      .getByRole("button", { name: "Delete account", exact: true })
      .click();
  }

  async expectConfirmationBlocked(value: string): Promise<void> {
    await this.page.getByLabel(/^Type /u).fill(value);
    await expect(
      this.page.getByRole("button", {
        name: /^Type your (email|username) first$/u,
      }),
    ).toBeDisabled();
  }

  async expectRefusal(sentence: string): Promise<void> {
    await expect(this.page.getByText(sentence, { exact: true })).toBeVisible();
  }
}
