import { expect, type Locator, type Page } from "@playwright/test";

import { at } from "../address";

/** The Inbox: its Waiting and All views, the open record pane and its decisions. */
export class InboxPage {
  private namespace?: string;

  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  private pane(): Locator {
    return this.page.getByLabel("Selected record");
  }

  async open(namespace: string, view?: "waiting" | "all"): Promise<void> {
    this.namespace = namespace;
    const address = at(this.web, "inbox");
    address.searchParams.set("namespace", namespace);
    if (view) address.searchParams.set("view", view);
    for (let attempt = 0; ; attempt += 1) {
      try {
        await this.page.goto(address.href);
        break;
      } catch (error) {
        if (
          attempt >= 2 ||
          !(error instanceof Error) ||
          !error.message.includes("ERR_ABORTED")
        )
          throw error;
      }
    }
    await expect(
      this.page.getByRole("heading", { level: 1, name: "Inbox", exact: true }),
    ).toBeVisible();
  }

  async select(rowText: string): Promise<void> {
    const row = this.page
      .locator("[data-queue-row], [data-all-row]")
      .filter({ hasText: rowText })
      .first();
    await expect(row).toBeVisible();
    await row.click();
  }

  async answer(text: string): Promise<void> {
    const pane = this.pane();
    await pane.getByRole("button", { name: /Write my own answer/i }).click();
    await pane.getByRole("textbox").fill(text);
    await pane
      .getByRole("button", { name: "Send answer", exact: true })
      .click();
  }

  async pick(option: string): Promise<void> {
    const pattern = new RegExp(
      option.replace(/[.*+?^${}()|[\]\\]/gu, "\\$&"),
      "i",
    );
    await this.pane()
      .getByRole("button", { name: pattern })
      .click({ force: true });
  }

  async undo(): Promise<void> {
    const pane = this.pane();
    await pane.getByRole("button", { name: "Undo", exact: true }).click();
    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toHaveCount(0);
  }

  async decide(label: string): Promise<void> {
    await this.pane().getByRole("button", { name: label, exact: true }).click();
  }

  async expectInAll(rowText: string, outcome: string): Promise<void> {
    if (!this.namespace) throw new Error("Open the Inbox before checking All");
    await this.open(this.namespace, "all");
    const row = this.page
      .locator("[data-all-row]")
      .filter({ hasText: rowText })
      .filter({ hasText: outcome })
      .first();
    await expect(row).toBeVisible();
  }
}
