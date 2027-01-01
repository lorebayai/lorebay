import { expect, type Locator, type Page } from "@playwright/test";

import { at } from "../address";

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
    goalTitle: string,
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
    const stops = dialog.locator("section").filter({
      has: this.page.getByRole("heading", { name: "Stops", exact: true }),
    });
    await expect(stops.getByText(agentName, { exact: true })).toBeVisible();
    await expect(
      stops.getByText("1 goal needs a new agent", { exact: true }),
    ).toBeVisible();
    const passesOn = dialog.locator("section").filter({
      has: this.page.getByRole("heading", { name: "Passes on", exact: true }),
    });
    await expect(passesOn.getByText(goalTitle, { exact: true })).toBeVisible();
    await expect(passesOn.getByText("You", { exact: true })).toBeVisible();
    if (phone) {
      await dialog.getByRole("button", { name: "Back", exact: true }).click();
      await expect(
        dialog.getByRole("button", { name: "See what changes", exact: true }),
      ).toBeFocused();
    }
  }

  /** Presses the button on a sheet whose facts grew, and reads the new ones. */
  async expectViewerChanged(goalTitle: string): Promise<void> {
    const dialog = this.page.getByRole("alertdialog");
    await dialog
      .getByRole("button", { name: "Make Viewer", exact: true })
      .click();
    await expect(
      dialog.getByText("This changed since you opened it.", { exact: true }),
    ).toBeVisible();
    await dialog
      .getByRole("button", { name: "See what changes", exact: true })
      .click();
    await expect(dialog.getByText(goalTitle, { exact: true })).toBeVisible();
    await dialog.getByRole("button", { name: "Back", exact: true }).click();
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
