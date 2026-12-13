import { expect, type Page } from "@playwright/test";

import { at } from "../address";

/** The page an email's unsubscribe link opens, signed in or out. */
export class UnsubscribePage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  async open(token: string): Promise<void> {
    const query = new URLSearchParams({ token }).toString();
    await this.page.goto(
      at(this.web, `notifications/unsubscribe?${query}`).href,
    );
  }

  async expectInvalid(): Promise<void> {
    await expect(
      this.page.getByRole("heading", {
        level: 1,
        name: "This unsubscribe link doesn't work.",
        exact: true,
      }),
    ).toBeVisible();
  }
}
