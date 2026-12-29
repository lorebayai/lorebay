import { expect, type Locator, type Page } from "@playwright/test";

import { at } from "../address";

export async function revealAndClick(
  root: Page | Locator,
  label: string,
): Promise<void> {
  const showRest = root.getByRole("button", {
    name: "Show the rest",
    exact: true,
  });
  const target = root.getByRole("button", { name: label, exact: true });
  for (let step = 0; step < 20; step += 1) {
    await expect(showRest.or(target)).toBeVisible();
    if (await target.isVisible()) break;
    try {
      await showRest.click({ timeout: 1000 });
    } catch {
      if (await target.isVisible()) break;
      throw new Error(`Neither Show the rest nor ${label} stayed visible`);
    }
  }
  await expect(target).toBeVisible();
  await target.click();
}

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

  async open(
    namespace: string,
    view?: "waiting" | "all" | "relayed",
    agent?: string,
  ): Promise<void> {
    this.namespace = namespace;
    const address = at(this.web, "inbox");
    address.searchParams.set("namespace", namespace);
    if (view) address.searchParams.set("view", view);
    if (agent) address.searchParams.set("agent", agent);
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

  async decide(label: string): Promise<void> {
    await this.pane().getByRole("button", { name: label, exact: true }).click();
  }

  async revealAndDecide(label: string): Promise<void> {
    await revealAndClick(this.pane(), label);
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
