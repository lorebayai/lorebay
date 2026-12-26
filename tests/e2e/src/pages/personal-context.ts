import { expect, type Locator, type Page } from "@playwright/test";

import { at } from "../address";

/** Personal context on a space's Knowledge landing page, and its panel. */
export class PersonalContextPage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  address(org: string, space: string): URL {
    return at(this.web, `${org}/${space}/knowledge`);
  }

  panel(): Locator {
    return this.page.getByRole("dialog", {
      name: "Personal context",
      exact: true,
    });
  }

  async openLanding(org: string, space: string): Promise<void> {
    await this.page.goto(this.address(org, space).href);
    await expect(
      this.page.getByRole("heading", { name: "Knowledge", exact: true }),
    ).toBeVisible();
  }

  async open(): Promise<Locator> {
    const direct = this.page.getByRole("button", {
      name: "Personal context",
      exact: true,
    });
    const overflow = this.page.getByRole("button", {
      name: "More for Knowledge",
      exact: true,
    });
    await direct.or(overflow).filter({ visible: true }).first().click();

    const panel = this.panel();
    const item = this.page.getByRole("menuitem", {
      name: "Personal context",
      exact: true,
    });
    await expect(panel.or(item)).toBeVisible();
    if (await item.isVisible()) await item.click();
    await expect(panel).toBeVisible();
    return panel;
  }

  async close(): Promise<void> {
    await this.panel()
      .getByRole("button", { name: "Close Personal context", exact: true })
      .click();
    await expect(this.panel()).toHaveCount(0);
  }

  async press(name: string): Promise<void> {
    await this.panel().getByRole("button", { name, exact: true }).click();
  }

  async expectText(text: string | RegExp): Promise<void> {
    await expect(this.panel()).toContainText(text);
  }

  async expectNoText(text: string | RegExp): Promise<void> {
    await expect(this.panel()).not.toContainText(text);
  }

  async startEdit(): Promise<void> {
    await this.panel()
      .getByRole("button", { name: /^(Edit|Add Personal context)$/u })
      .click();
    await expect(this.panel().getByRole("textbox")).toBeVisible();
  }

  async fillDraft(text: string): Promise<void> {
    await this.panel().getByRole("textbox").fill(text);
  }

  async draftValue(): Promise<string> {
    return this.panel().getByRole("textbox").inputValue();
  }

  async save(): Promise<void> {
    await this.press("Save");
  }

  async edit(text: string): Promise<void> {
    await this.startEdit();
    await this.fillDraft(text);
    await this.save();
    await expect(this.panel().getByRole("textbox")).toHaveCount(0);
  }

  async decline(): Promise<void> {
    await this.press("Decline");
  }

  async approve(): Promise<void> {
    await this.press("Approve");
  }

  async chooseLines(first: number, last: number): Promise<void> {
    const list = this.panel().getByRole("listbox", {
      name: "Lines to share",
    });
    const options = list.getByRole("option");
    await options.nth(first - 1).click();
    if (last !== first) await options.nth(last - 1).click();
  }

  async previewShare({
    first,
    last,
    path,
    summary,
  }: {
    first: number;
    last: number;
    path: string;
    summary: string;
  }): Promise<void> {
    await this.press("Propose to Knowledge");
    await this.chooseLines(first, last);
    await this.panel()
      .getByLabel("Folder and page name", { exact: true })
      .fill(path);
    await this.panel().getByLabel("Summary", { exact: true }).fill(summary);
    await this.press("Preview");
    await this.expectText("Review before sending");
  }

  async sendShare(): Promise<void> {
    await this.press("Send for review");
    await this.expectText("Sent for review");
  }

  async removeLines(): Promise<void> {
    await this.press("Remove lines");
  }

  async openDeleteConfirmation(): Promise<Locator> {
    await this.press("Delete");
    const dialog = this.page.getByRole("alertdialog");
    await expect(dialog).toBeVisible();
    await expect(dialog).toContainText("Delete Personal context?");
    return dialog;
  }

  async confirmDelete(dialog: Locator): Promise<void> {
    await dialog.getByRole("button", { name: "Delete", exact: true }).click();
    await expect(dialog).toHaveCount(0);
  }
}
