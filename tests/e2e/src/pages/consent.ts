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
    await expect(
      this.page.locator('input[type="radio"][name="posting"]'),
    ).toHaveCount(0);
    // "Only to you" is preselected, with the question folded behind one line.
    if (postingChoice === "team") {
      await this.page.getByText("Change this.", { exact: true }).click();
      await posting
        .getByRole("radio", { name: "In a shared team channel", exact: true })
        .check();
    }
    await connect.click();
  }
}
