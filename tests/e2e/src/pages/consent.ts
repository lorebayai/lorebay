import { expect, type Page } from "@playwright/test";

/** Where a connected tool can post in spaces it joins. */
export type PostingChoice = "only_to_you" | "team";

/** The consent page an agent's authorization request opens. */
export class ConsentPage {
  constructor(private readonly page: Page) {}

  /** Connects `tool`, choosing where it posts when the page asks. */
  async connect(
    tool: string,
    postingChoice: PostingChoice = "only_to_you",
  ): Promise<void> {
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
      const label =
        postingChoice === "team" ? "In a shared team channel" : "Only to you";
      const radio = posting.getByRole("radio", { name: label, exact: true });
      if (!(await radio.isChecked())) await radio.check();
    }
    await connect.click();
  }
}
