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

  async expectAddPeoplePerson(candidateName: string): Promise<void> {
    await this.page.getByRole("button", { name: "Add people" }).click();
    const dialog = this.page.getByRole("dialog");
    await expect(dialog).toBeVisible();
    await dialog
      .getByLabel("Find a person", { exact: true })
      .fill(candidateName);
    const picker = dialog.getByRole("combobox", {
      name: "Person",
      exact: true,
    });
    if (await picker.isVisible()) {
      await picker.click();
      await this.page
        .getByRole("option", { name: candidateName, exact: true })
        .first()
        .click();
    }
    await expect(
      dialog.getByText(candidateName, { exact: true }).first(),
    ).toBeVisible();
    await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(dialog).toHaveCount(0);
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

  async expectMemberClosedOpen(name: string): Promise<void> {
    await this.memberButton(name).click();
    await expect(
      this.page.getByRole("combobox", {
        name: `Role for ${name}`,
        exact: true,
      }),
    ).toBeVisible();
  }

  async chooseRole(
    name: string,
    role: "Owner" | "Admin" | "Contributor" | "Viewer",
  ): Promise<void> {
    await this.page
      .getByRole("combobox", { name: `Role for ${name}`, exact: true })
      .click();
    await this.page
      .getByRole("option", { name: new RegExp(`^${role}\\b`, "u") })
      .click();
  }

  async expectViewerDialog(
    name: string,
    agentName: string,
    effects: readonly string[],
  ): Promise<void> {
    const dialog = this.page.getByRole("alertdialog");
    await expect(dialog).toBeVisible();
    await expect(
      dialog.getByRole("heading", {
        name: `Make ${name} a Viewer?`,
        exact: true,
      }),
    ).toBeVisible();
    await expect(dialog.getByText(agentName, { exact: true })).toBeVisible();
    await expect(dialog.getByText("Reads only", { exact: true })).toBeVisible();
    for (const effect of effects) {
      await expect(dialog.getByText(effect, { exact: true })).toBeVisible();
    }
  }

  async confirmViewer(name: string): Promise<void> {
    const dialog = this.page.getByRole("alertdialog");
    await dialog
      .getByRole("button", {
        name: `Make ${firstWord(name)} a Viewer`,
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
      this.memberButton(name).filter({ hasText: "Former" }),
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
