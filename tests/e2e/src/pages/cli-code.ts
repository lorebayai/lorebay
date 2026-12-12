import { expect, type Page } from "@playwright/test";

import { at } from "../address";

/** The CLI code page, where a signed-in person confirms the code `lorebay login` printed. */
export class CliCodePage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  async expectUnavailable(): Promise<void> {
    await this.page.goto(at(this.web, "sign-in/code").href);
    await expect(
      this.page.getByText("This server's web doesn't show this page.", {
        exact: true,
      }),
    ).toBeVisible();
  }

  /** Confirms `code` for the namespace named `worksIn`, when the page asks for one. */
  async confirm(code: string, worksIn: string): Promise<void> {
    const query = new URLSearchParams({ code }).toString();
    await this.page.goto(at(this.web, `sign-in/code?${query}`).href);
    const confirm = this.page.getByRole("button", {
      name: "Confirm",
      exact: true,
    });
    await expect(confirm).toBeVisible();
    const group = this.page.getByRole("radiogroup", {
      name: "Works in",
      exact: true,
    });
    // Hydration replaces the native radios; a check made during the swap is lost.
    await expect(group.locator('input[name="namespace"]')).toHaveCount(0);
    if (await group.isVisible()) {
      await group.getByRole("radio", { name: worksIn, exact: true }).check();
    }
    await confirm.click();
    await expect(
      this.page.getByText(
        /^The Lorebay CLI on .+ is signed in\. You can close this\.$/,
      ),
    ).toBeVisible();
  }
}
