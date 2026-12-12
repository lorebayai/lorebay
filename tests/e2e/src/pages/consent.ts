import { expect, type Page } from "@playwright/test";

/** The consent page an agent's authorization request opens. */
export class ConsentPage {
  constructor(private readonly page: Page) {}

  /** Connects `tool`, posting only to the person where the page asks. */
  async connect(tool: string): Promise<void> {
    const connect = this.page.getByRole("button", {
      name: `Connect ${tool}`,
      exact: true,
    });
    await expect(connect).toBeVisible();
    const posting = this.page.getByRole("radiogroup", {
      name: "Where does this tool post?",
      exact: true,
    });
    // Hydration replaces the native radios; a check made during the swap is lost.
    await expect(this.page.locator('input[name="posting"]')).toHaveCount(0);
    if (await posting.isVisible()) {
      const onlyToYou = posting.getByRole("radio", {
        name: "Only to you",
        exact: true,
      });
      if (!(await onlyToYou.isChecked())) await onlyToYou.check();
    }
    await connect.click();
  }
}
