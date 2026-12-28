import { expect, type Locator, type Page } from "@playwright/test";

import { isSignInFor } from "../address";
import { linkNotice } from "./notices";

const yourAccount = /^\S+ \u2068(.+)\u2069: your account$/;

/** The shell around a signed-in page: the area rail, the avatar menu and Help and shortcuts. */
export class Shell {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  /** Waits for a signed-in page: the shell at either width, or the notice where it isn't released. */
  async expectLoaded(): Promise<void> {
    const phone = this.page.getByRole("navigation", {
      name: "Phone navigation",
      exact: true,
    });
    await expect(
      this.areas().or(phone).or(linkNotice(this.page)).first(),
    ).toBeVisible({ timeout: 60_000 });
  }

  /** Expects the area rail to name the namespace the page is in. */
  async expectNamespace(name: string): Promise<void> {
    const areas = this.areas();
    const header = areas.getByTitle(name, { exact: true });
    await expect(
      header.and(areas.getByText(name, { exact: true })),
    ).toBeVisible();
  }

  /** Expects the page to stand outside the shell. */
  async expectNone(): Promise<void> {
    await expect(this.areas()).toHaveCount(0);
  }

  areaLink(name: string): Locator {
    return this.areas().getByRole("link", { name, exact: true });
  }

  phoneLink(name: string): Locator {
    return this.page
      .getByRole("navigation", { name: "Phone navigation", exact: true })
      .getByRole("link", { name, exact: true });
  }

  settingsItem(name: string): Locator {
    return this.page
      .getByRole("navigation", { name: /settings$/iu })
      .getByRole("button", { name, exact: true });
  }

  currentSettingsItem(): Locator {
    return this.page
      .getByRole("navigation", { name: /settings$/iu })
      .getByRole("button")
      .and(this.page.locator('[aria-current="page"]'));
  }

  async openSettingsIndex(): Promise<void> {
    await this.page.getByRole("button", { name: "Back", exact: true }).click();
  }

  async openSettingsMe(): Promise<void> {
    await this.page
      .getByRole("navigation", { name: "Phone navigation", exact: true })
      .getByRole("button", { name: "Me", exact: true })
      .click();
  }

  settingsIndexEntry(name: string): Locator {
    return this.page.getByRole("link", { name, exact: true });
  }

  async usePhone(): Promise<void> {
    await this.page.setViewportSize({ width: 400, height: 800 });
  }

  async searchPages(query: string): Promise<Locator> {
    const menu = await this.openAccountMenu();
    await this.page.keyboard.press("Escape");
    await expect(menu).toBeHidden();
    await this.page.keyboard.press("Control+k");
    const dialog = this.page.getByRole("dialog", {
      name: "Search",
      exact: true,
    });
    await expect(dialog).toBeVisible();
    await dialog.getByRole("combobox").fill(query);
    return dialog;
  }

  async closeSearch(): Promise<void> {
    await this.page.keyboard.press("Escape");
    await expect(
      this.page.getByRole("dialog", { name: "Search", exact: true }),
    ).toBeHidden();
  }

  async openAccountMenu(): Promise<Locator> {
    const trigger = this.page.getByRole("button", { name: yourAccount });
    await expect(trigger).toBeVisible();
    // The shell keeps the account menu inert until it hydrates, and a click before then opens nothing.
    await expect(
      this.page.locator("[inert]").filter({ has: trigger }),
    ).toHaveCount(0);
    const label = (await trigger.getAttribute("aria-label")) ?? "";
    const person = label.replace(yourAccount, "$1");
    await trigger.click();
    const menu = this.page.getByRole("menu", { name: person, exact: true });
    await expect(menu).toBeVisible();
    return menu;
  }

  menuItem(menu: Locator, name: string): Locator {
    return menu.getByRole("menuitem", { name, exact: true });
  }

  async openNamespaceMenu(name: string): Promise<Locator> {
    const trigger = this.page.getByRole("button", {
      name: new RegExp(
        `^\\S+ \u2068${name.replace(/[.*+?^${}()|[\]\\]/gu, "\\$&")}\u2069 menu$`,
        "u",
      ),
    });
    await expect(trigger).toBeVisible();
    await expect(
      this.page.locator("[inert]").filter({ has: trigger }),
    ).toHaveCount(0);
    await trigger.click();
    const menu = this.page.getByRole("menu", { name, exact: true });
    await expect(menu).toBeVisible();
    return menu;
  }

  /** The Help and shortcuts item; where the `?` shortcut is on, its name ends with that key's spoken name. */
  helpItem(menu: Locator): Locator {
    return menu.getByRole("menuitem", { name: /^Help and shortcuts/ });
  }

  async expectHelpShortcut(menu: Locator, shown: boolean): Promise<void> {
    const hint = this.helpItem(menu).getByText("Question mark", {
      exact: true,
    });
    await expect(hint).toHaveCount(shown ? 1 : 0);
  }

  /** Signs this browser out from the avatar menu. */
  async signOut(): Promise<void> {
    const menu = await this.openAccountMenu();
    await this.menuItem(menu, "Sign out").click();
    await this.page.waitForURL((url) => isSignInFor(url, this.web));
  }

  async openShortcuts(): Promise<Locator> {
    const menu = await this.openAccountMenu();
    await this.helpItem(menu).click();
    const shortcuts = this.shortcuts();
    await expect(shortcuts).toBeVisible();
    return shortcuts;
  }

  shortcuts(): Locator {
    return this.page.getByRole("dialog", {
      name: "Help and shortcuts",
      exact: true,
    });
  }

  singleKeys(shortcuts: Locator): Locator {
    return shortcuts.getByRole("switch", { name: "Single-key shortcuts" });
  }

  /** Turns Single-key shortcuts on or off in an open Help and shortcuts, and waits for the saved state. */
  async setSingleKeys(shortcuts: Locator, on: boolean): Promise<void> {
    const toggle = this.singleKeys(shortcuts);
    if ((await toggle.isChecked()) !== on) await toggle.click();

    // The live switch updates before the save finishes, so read the preference from a fresh page.
    const address = this.page.url();
    const probe = await this.page.context().newPage();
    try {
      const shell = new Shell(probe, this.web);
      await expect(async () => {
        await probe.goto(address, { waitUntil: "domcontentloaded" });
        const dialog = await shell.openShortcuts();
        expect(await shell.singleKeys(dialog).isChecked()).toBe(on);
      }).toPass({ timeout: 10_000 });
    } finally {
      await probe.close();
    }

    await expect(toggle).toBeChecked({ checked: on });
  }

  private areas() {
    return this.page.getByRole("navigation", { name: "Areas", exact: true });
  }
}
