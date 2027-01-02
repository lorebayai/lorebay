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
      this.page.getByRole("heading", { name: "Profile", exact: true }),
    ).toBeVisible();
  }

  async changeUsername(username: string): Promise<void> {
    await this.page
      .getByRole("button", { name: "Edit username", exact: true })
      .click();
    const field = this.page.getByLabel("Username", { exact: true });
    await field.fill(username);
    await this.page.getByRole("button", { name: "Save", exact: true }).click();
    await expect(field).toHaveCount(0);
  }

  async changeEmail(
    email: string,
    submitFreshSignIn: () => Promise<void>,
  ): Promise<void> {
    await this.page
      .getByRole("button", { name: "Edit email", exact: true })
      .click();
    const dialog = this.page.getByRole("dialog");
    const field = dialog.getByLabel("New email", { exact: true });
    await field.fill(email);
    await dialog.getByRole("button", { name: /^Send links?$/u }).click();
    const pendingHint = this.page
      .locator('[data-slot="settings-row-group"]')
      .getByText(email);
    const freshSignIn = this.page.getByRole("button", {
      name: "Sign in",
      exact: true,
    });
    await expect(pendingHint.or(freshSignIn).first()).toBeVisible();
    if (/\/sign-in/u.test(this.page.url())) {
      await submitFreshSignIn();
      await this.page.waitForURL(/\/settings\/profile/u);
      await expect(
        this.page.getByRole("heading", { name: "Profile", exact: true }),
      ).toBeVisible();
    }
    await expect(field).toHaveCount(0);
    await expect(pendingHint).toBeVisible();
  }

  async readEmail(): Promise<string | undefined> {
    const details = this.page.getByRole("region", {
      name: "Profile details",
      exact: true,
    });
    const emailRow = details
      .locator('[data-slot="settings-row-group"]')
      .filter({ has: this.page.getByText("Email", { exact: true }) });
    if ((await emailRow.count()) === 0) return undefined;
    const text = (await emailRow.locator("bdi").first().textContent())?.trim();
    return text || undefined;
  }

  async expectDetails(details: {
    readonly name?: string;
    readonly username?: string;
    readonly email: string;
  }): Promise<void> {
    const region = this.page.getByRole("region", {
      name: "Profile details",
      exact: true,
    });
    if (details.name !== undefined) {
      await expect(
        region.getByText(details.name, { exact: true }),
      ).toBeVisible();
    }
    await expect(
      region.getByText(details.email, { exact: true }),
    ).toBeVisible();
    if (details.username !== undefined) {
      await expect(
        region.getByText(new RegExp(`/${details.username}$`, "u")),
      ).toBeVisible();
    }
  }
}
