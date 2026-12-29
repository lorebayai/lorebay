import { expect, type Locator, type Page } from "@playwright/test";

import { at } from "../address";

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

  private memberButton(personId: string): Locator {
    return this.page
      .getByRole("button")
      .and(this.page.locator(`[data-member="${personId}"]`));
  }

  async expectMemberListed(personId: string): Promise<void> {
    await expect(this.memberButton(personId)).toBeVisible();
  }

  async expectMemberNotListed(personId: string): Promise<void> {
    await expect(this.memberButton(personId)).toHaveCount(0);
  }

  async openMember(personId: string, name: string): Promise<void> {
    await this.memberButton(personId).click();
    await expect(
      this.page.getByRole("button", {
        name: `Actions for \u2068${name}\u2069`,
        exact: true,
      }),
    ).toBeVisible();
  }

  async expectMemberClosedOpen(personId: string, name: string): Promise<void> {
    await this.memberButton(personId).click();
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
