import { expect, type Locator, type Page } from "@playwright/test";

import { at } from "../address";

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/gu, "\\$&");
}

function firstWord(name: string): string {
  return name.split(" ")[0] ?? name;
}

/** A space's Members page, with its person record and removal dialog. */
export class SpaceMembersPage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  async open(namespace: string, space: string): Promise<void> {
    await this.page.goto(at(this.web, `${namespace}/${space}/members`).href);
    await expect(
      this.page.getByRole("heading", {
        level: 1,
        name: "Members",
        exact: true,
      }),
    ).toBeVisible();
  }

  private memberButton(name: string): Locator {
    return this.page.getByRole("button", {
      name: new RegExp(`^${escapeRegExp(name)}(?:\\s|$)`, "u"),
    });
  }

  async expectMemberListed(name: string): Promise<void> {
    await expect(this.memberButton(name)).toBeVisible();
  }

  async openMember(name: string): Promise<void> {
    await this.memberButton(name).click();
    await expect(
      this.page.getByRole("button", {
        name: `Actions for ${name}`,
        exact: true,
      }),
    ).toBeVisible();
  }

  async startRemove(name: string, spaceName: string): Promise<void> {
    await this.page
      .getByRole("button", { name: `Actions for ${name}`, exact: true })
      .click();
    await this.page
      .getByRole("menuitem", {
        name: `Remove from ${spaceName}…`,
        exact: true,
      })
      .click();
  }

  async expectRemoveDialog(name: string, agentName: string): Promise<void> {
    const dialog = this.page.getByRole("alertdialog");
    await expect(dialog).toBeVisible();
    await expect(
      dialog.getByRole("heading", {
        name: `Remove ${name} from `,
      }),
    ).toBeVisible();
    await expect(dialog.getByText(agentName, { exact: true })).toBeVisible();
  }

  async keepMember(name: string): Promise<void> {
    const dialog = this.page.getByRole("alertdialog");
    await dialog
      .getByRole("button", { name: `Keep ${firstWord(name)}`, exact: true })
      .click();
    await expect(dialog).toHaveCount(0);
  }

  async confirmRemove(name: string): Promise<void> {
    const dialog = this.page.getByRole("alertdialog");
    await dialog
      .getByRole("button", { name: `Remove ${firstWord(name)}`, exact: true })
      .click();
    await expect(dialog).toHaveCount(0);
  }

  async expectRemovedReceipt(name: string, spaceName: string): Promise<void> {
    await expect(
      this.page
        .getByRole("status")
        .filter({ hasText: `${name} was removed from ${spaceName}.` }),
    ).toBeVisible();
  }
}
