import { expect, type Page } from "@playwright/test";

import { at } from "../address";

/** Settings › Profile, where a person changes their name, username, email and time zone. */
export class ProfileSettingsPage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  async open(): Promise<void> {
    await this.page.goto(at(this.web, "settings/profile").href);
    await expect(
      this.page.getByRole("heading", { name: "Your profile", exact: true }),
    ).toBeVisible();
  }

  async changeUsername(username: string): Promise<void> {
    await this.page
      .getByRole("button", { name: "Edit username", exact: true })
      .click();
    await this.page.getByLabel("Username", { exact: true }).fill(username);
    const save = this.page.getByRole("button", { name: "Save", exact: true });
    await save.click();
    await expect(save).toBeHidden();
  }
}
