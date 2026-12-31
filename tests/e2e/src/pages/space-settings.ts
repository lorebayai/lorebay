import { expect, type Page } from "@playwright/test";

import { at } from "../address";

/** A space's Settings tab: archiving and restoring the space. */
export class SpaceSettingsPage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  address(org: string, space: string): URL {
    return at(this.web, `${org}/${space}/settings`);
  }

  async open(org: string, space: string): Promise<void> {
    await this.page.goto(this.address(org, space).href);
  }

  async archive(): Promise<void> {
    await this.page
      .getByRole("button", { name: "Open End this space", exact: true })
      .click();
    await this.page
      .getByRole("button", { name: "Archive…", exact: true })
      .click();
    await this.page
      .getByRole("alertdialog")
      .getByRole("button", { name: "Archive the space", exact: true })
      .click();
    await expect(
      this.page.getByRole("button", { name: "Restore", exact: true }),
    ).toBeVisible();
  }

  async restore(): Promise<void> {
    await this.page
      .getByRole("button", { name: "Restore", exact: true })
      .click();
    await expect(
      this.page.getByRole("button", { name: "Archive…", exact: true }),
    ).toBeVisible();
  }
}
