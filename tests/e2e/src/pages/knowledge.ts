import { expect, type Page } from "@playwright/test";

import { at } from "../address";

/** A space's Knowledge pages: landing, folders, entries, revisions, history and editor. */
export class KnowledgePage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  address(org: string, space: string, ...segments: string[]): URL {
    const suffix = segments.length
      ? `/${segments.map(encodeURIComponent).join("/")}`
      : "";
    return at(this.web, `${org}/${space}/knowledge${suffix}`);
  }

  async openLanding(org: string, space: string): Promise<void> {
    await this.page.goto(this.address(org, space).href);
    await expect(
      this.page.getByRole("heading", { name: "Knowledge", exact: true }),
    ).toBeVisible();
  }

  async openFolder(name: string, expectedSlug: string): Promise<void> {
    await this.page
      .getByRole("link", { name: new RegExp(`^${name}\\b`) })
      .first()
      .click();
    await expect(this.page).toHaveURL(
      new RegExp(`/knowledge/${expectedSlug}$`),
    );
  }

  async openEntry(name: string, expectedPath: string): Promise<void> {
    await this.page
      .getByRole("link", { name: new RegExp(`^${name}\\b`) })
      .first()
      .click();
    await expect(this.page).toHaveURL(
      new RegExp(`/knowledge/${expectedPath}$`),
    );
  }

  async openEntryVersion(
    org: string,
    space: string,
    path: string,
    version: number,
  ): Promise<void> {
    const url = this.address(org, space, ...path.split("/"));
    url.searchParams.set("r", String(version));
    await this.page.goto(url.href);
  }

  async openEntryAction(entryName: string, action: string): Promise<void> {
    await this.page
      .getByRole("button", { name: `More for ${entryName}`, exact: true })
      .click();
    await this.page
      .getByRole("menuitem", { name: action, exact: true })
      .click();
  }

  async editBody(
    entryName: string,
    body: string,
    submitLabel: "Publish" | "Ask for approval",
  ): Promise<void> {
    await this.openEntryAction(entryName, "Edit entry");
    await this.page.getByRole("radio", { name: "Write", exact: true }).click();
    const field = this.page.getByRole("textbox", { name: "Body", exact: true });
    await field.fill(body);
    await this.page
      .getByRole("button", { name: submitLabel, exact: true })
      .click();
    const confirmName =
      submitLabel === "Publish" ? "Publish this change?" : "Ask for approval?";
    const confirm = this.page
      .getByRole("region", { name: confirmName, exact: true })
      .or(this.page.getByRole("dialog", { name: confirmName, exact: true }));
    await confirm
      .getByRole("button", { name: submitLabel, exact: true })
      .click();
  }

  async openHistory(entryName: string): Promise<void> {
    await this.openEntryAction(entryName, "History");
    await expect(this.page).toHaveURL(/\/history$/);
    await expect(
      this.page.getByRole("button", { name: /^v1\b/ }),
    ).toBeVisible();
  }

  async expectNoEdit(entryName: string): Promise<void> {
    await expect(
      this.page.getByRole("button", { name: "New entry", exact: true }),
    ).toHaveCount(0);
    await this.page
      .getByRole("button", { name: `More for ${entryName}`, exact: true })
      .click();
    await expect(
      this.page.getByRole("menuitem", { name: "Edit entry", exact: true }),
    ).toHaveCount(0);
    await this.page.keyboard.press("Escape");
  }
}
