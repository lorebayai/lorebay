import { expect, type Locator, type Page } from "@playwright/test";

import { at } from "../address";

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/gu, "\\$&");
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

  private memberButton(username: string): Locator {
    return this.page
      .getByRole("button")
      .and(this.page.locator(`[data-member="${username}"]`));
  }

  async expectMemberListed(username: string): Promise<void> {
    await expect(this.memberButton(username)).toBeVisible();
  }

  async openMember(username: string, name: string): Promise<void> {
    await this.memberButton(username).click();
    await expect(
      this.page.getByRole("button", {
        name: `Actions for \u2068${name}\u2069`,
        exact: true,
      }),
    ).toBeVisible();
  }

  async expectMemberClosedOpen(username: string, name: string): Promise<void> {
    await this.memberButton(username).click();
    await expect(
      this.page.getByRole("combobox", {
        name: `Role for \u2068${name}\u2069`,
        exact: true,
      }),
    ).toBeVisible();
  }

  async chooseRole(
    name: string,
    role: "Owner" | "Admin" | "Contributor" | "Viewer",
  ): Promise<void> {
    await this.page
      .getByRole("combobox", {
        name: `Role for \u2068${name}\u2069`,
        exact: true,
      })
      .click();
    await this.page
      .getByRole("option", { name: new RegExp(`^${role}\\b`, "u") })
      .click();
  }

  async expectViewerDialog(
    name: string,
    agentName: string,
    effects: readonly string[],
    phone = false,
  ): Promise<void> {
    const dialog = this.page.getByRole("alertdialog");
    await expect(dialog).toBeVisible();
    await expect(
      dialog.getByRole("heading", {
        name: `Make ${name} a Viewer?`,
        exact: true,
      }),
    ).toBeVisible();
    await dialog
      .getByRole("button", { name: "See what changes", exact: true })
      .click();
    const section = dialog
      .getByRole("heading", { name: agentName, exact: true })
      .locator("..");
    await expect(section).toBeVisible();
    const row = section.locator("div").filter({ hasText: effects[0] ?? "" });
    for (const effect of effects.slice(0, 2)) {
      await expect(row.getByText(effect, { exact: true })).toBeVisible();
    }
    for (const effect of effects.slice(2)) {
      await expect(dialog.getByText(effect, { exact: true })).toBeVisible();
    }
    if (phone) {
      await dialog.getByRole("button", { name: "Back", exact: true }).click();
      await expect(
        dialog.getByRole("button", { name: "See what changes", exact: true }),
      ).toBeFocused();
    }
  }

  async confirmViewer(name: string): Promise<void> {
    const dialog = this.page.getByRole("alertdialog");
    await dialog
      .getByRole("button", {
        name: "Make Viewer",
        exact: true,
      })
      .click();
    await expect(dialog).toHaveCount(0);
    await expect(
      this.page
        .getByRole("status")
        .filter({ hasText: `${name} is now a Viewer.` }),
    ).toBeVisible();
  }

  async filterFormer(): Promise<void> {
    await this.page
      .getByRole("button", { name: "Membership", exact: true })
      .click();
    await this.page.getByRole("menuitemcheckbox", { name: /^Former/u }).click();
    await this.page.keyboard.press("Escape");
  }

  async expectFormerAgent(name: string): Promise<void> {
    await expect(
      this.page
        .getByRole("button", {
          name: new RegExp(`^${escapeRegExp(name)}(?:\\s|$)`, "u"),
        })
        .filter({ hasText: "Former" }),
    ).toBeVisible();
  }

  async startRemove(name: string, spaceName: string): Promise<void> {
    await this.page
      .getByRole("button", {
        name: `Actions for \u2068${name}\u2069`,
        exact: true,
      })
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
        name: `Remove ${name}?`,
      }),
    ).toBeVisible();
    await expect(dialog.getByText(agentName, { exact: true })).toBeVisible();
  }

  async keepMember(): Promise<void> {
    const dialog = this.page.getByRole("alertdialog");
    await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(dialog).toHaveCount(0);
  }

  async confirmRemove(): Promise<void> {
    const dialog = this.page.getByRole("alertdialog");
    await dialog.getByRole("button", { name: "Remove", exact: true }).click();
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
