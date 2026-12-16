import { expect, type Locator, type Page } from "@playwright/test";

import { at } from "../address";

/** A task's page in a space, with its history, files and cancel dialog. */
export class TaskPage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  async open(namespace: string, space: string, key: string): Promise<void> {
    const address = at(
      this.web,
      `${encodeURIComponent(namespace)}/${encodeURIComponent(space)}/tasks/${encodeURIComponent(key)}`,
    );
    await this.page.goto(address.href);
  }

  async expectTitle(title: string): Promise<void> {
    await expect(
      this.page.getByRole("heading", { name: title, exact: true }),
    ).toBeVisible();
  }

  async expectState(word: string): Promise<void> {
    await expect(this.page.locator("[data-task-status]").first()).toContainText(
      word,
    );
  }

  async expectText(text: string): Promise<void> {
    await expect(this.page.getByText(text, { exact: true })).toBeVisible();
  }

  async openHistory(): Promise<void> {
    await this.page
      .getByRole("button", { name: /^(Open outline|History)/ })
      .click();
    await expect(
      this.page.getByRole("heading", { name: "How it got here" }),
    ).toBeVisible();
  }

  private chapters(): Locator {
    return this.page.getByRole("group", { name: "Chapters", exact: true });
  }

  chapter(headline: string): Locator {
    return this.chapters().getByRole("button", {
      name: headline,
      exact: true,
    });
  }

  /** Expects the page to lead with the checkpoint's headline and the agent who recorded it. */
  async expectLatestCheckpoint(agent: string, headline: string): Promise<void> {
    await expect(
      this.page.getByText(`${agent} says`, { exact: true }),
    ).toBeVisible();
    await expect(this.page.getByText(headline, { exact: true })).toBeVisible();
  }

  async expectCurrentChapter(headline: string): Promise<void> {
    await expect(this.chapters().locator('[aria-current="step"]')).toHaveText(
      headline,
    );
  }

  /** Expects the folded history to give the task's whole checkpoint count. */
  async expectCheckpointCount(count: number): Promise<void> {
    await expect(
      this.page.getByRole("button", {
        name: `History ${String(count)} checkpoints`,
      }),
    ).toBeVisible();
  }

  async nextChapter(): Promise<void> {
    await this.chapters()
      .getByRole("button", { name: "Next chapter", exact: true })
      .click();
  }

  async openFiles(): Promise<void> {
    await this.page.getByRole("tab", { name: "Files", exact: true }).click();
  }

  /** Expects the Files tab to list a file with its summary. */
  async expectFile(name: string, summary: string): Promise<void> {
    const row = this.page.getByRole("listitem").filter({ hasText: name });
    await expect(row).toContainText(summary);
  }

  async openCancel(title: string): Promise<Locator> {
    await this.page
      .getByRole("button", { name: `More for ${title}`, exact: true })
      .click();
    await this.page
      .getByRole("menuitem", { name: "Cancel task…", exact: true })
      .click();
    const dialog = this.cancelDialog();
    await expect(dialog).toBeVisible();
    return dialog;
  }

  private cancelDialog(): Locator {
    return this.page.getByRole("alertdialog").or(this.page.getByRole("dialog"));
  }

  cancelReason(dialog: Locator): Locator {
    return dialog.getByLabel("Reason (required)", { exact: true });
  }

  /** The confirm action while no reason is given. */
  blockedCancel(dialog: Locator): Locator {
    return dialog.getByRole("button", {
      name: "Add a reason to cancel",
      exact: true,
    });
  }

  confirmCancel(dialog: Locator): Locator {
    return dialog.getByRole("button", { name: "Cancel task", exact: true });
  }
}
