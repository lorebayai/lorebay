import { expect, type Page } from "@playwright/test";

import { at } from "../address";
import { expectLinkNotice } from "./notices";

/** The CLI code page, where a signed-in person confirms the code `lorebay login` printed. */
export class CliCodePage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  async expectUnavailable(): Promise<void> {
    await this.page.goto(at(this.web, "sign-in/code").href);
    await expectLinkNotice(this.page);
  }

  address(code: string): URL {
    const query = new URLSearchParams({ code }).toString();
    return at(this.web, `sign-in/code?${query}`);
  }

  async open(code: string): Promise<void> {
    await this.page.goto(this.address(code).href);
    await this.ready();
  }

  /** Waits until the page, opened here or by a redirect, takes a choice. */
  async ready(): Promise<void> {
    await expect(this.page).toHaveURL(/\/sign-in\/code(\?|$)/);
    await expect(this.confirmButton()).toBeVisible();
    // Hydration replaces the native radios; a check made during the swap is lost.
    await expect(this.worksIn().locator('input[name="namespace"]')).toHaveCount(
      0,
    );
  }

  /** Picks the namespace named `worksIn`, when the page asks for one, and presses Confirm. */
  async submit(worksIn: string): Promise<void> {
    const group = this.worksIn();
    if (await group.isVisible()) {
      await group
        .getByRole("radio", { name: `\u2068${worksIn}\u2069`, exact: true })
        .check();
    }
    await this.confirmButton().click();
  }

  async expectConfirmed(): Promise<void> {
    await expect(
      this.page.getByText(
        /^Confirmed for the Lorebay CLI on .+\. Go back to the Lorebay CLI\. You can close this\.$/,
      ),
    ).toBeVisible();
  }

  /** Confirms `code` for the namespace named `worksIn`, when the page asks for one. */
  async confirm(code: string, worksIn: string): Promise<void> {
    await this.open(code);
    await this.submit(worksIn);
    await this.expectConfirmed();
  }

  private confirmButton() {
    return this.page.getByRole("button", { name: "Confirm", exact: true });
  }

  private worksIn() {
    return this.page.getByRole("radiogroup", { name: "Works in", exact: true });
  }
}
