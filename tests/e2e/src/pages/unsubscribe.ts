import { expect, type Page } from "@playwright/test";

import { at } from "../address";

export type UnsubscribeCategory = "waiting-on-you" | "digest";

const copy: Record<
  UnsubscribeCategory,
  { question: string; action: string; offHeading: string; cancel: string }
> = {
  "waiting-on-you": {
    question: "Turn off request emails?",
    action: "Turn them off",
    offHeading: "Request emails are off",
    cancel: "Keep them on",
  },
  digest: {
    question: "Turn off the digest?",
    action: "Turn it off",
    offHeading: "The digest is off",
    cancel: "Keep it on",
  },
};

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
    await this.expectHeading("This unsubscribe link doesn't work.");
  }

  async expectConfirm(category: UnsubscribeCategory): Promise<void> {
    await this.expectHeading(copy[category].question);
  }

  async turnOff(category: UnsubscribeCategory): Promise<void> {
    await this.page
      .getByRole("button", { name: copy[category].action, exact: true })
      .click();
  }

  async expectOff(category: UnsubscribeCategory): Promise<void> {
    await this.expectHeading(copy[category].offHeading);
  }

  async keep(category: UnsubscribeCategory): Promise<void> {
    await this.page
      .getByRole("button", { name: copy[category].cancel, exact: true })
      .click();
  }

  async expectKept(): Promise<void> {
    await this.expectHeading("Your email settings are unchanged.");
  }

  private async expectHeading(name: string): Promise<void> {
    await expect(
      this.page.getByRole("heading", { level: 1, name, exact: true }),
    ).toBeVisible();
  }
}
