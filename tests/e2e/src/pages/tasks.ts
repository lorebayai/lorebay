import { expect, type Locator, type Page } from "@playwright/test";

import { at, sameAddress } from "../address";

/** A task's page in a space, with its history, files and cancel dialog. */
export class TaskPage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  private async expectAt(path: string): Promise<void> {
    await expect(this.page).toHaveURL((url) =>
      sameAddress(url, at(this.web, path)),
    );
  }

  async open(namespace: string, space: string, key: string): Promise<void> {
    const address = at(
      this.web,
      `${encodeURIComponent(namespace)}/${encodeURIComponent(space)}/tasks/${encodeURIComponent(key)}`,
    );
    await this.page.goto(address.href);
  }

  async openAt(path: string, expected = path): Promise<void> {
    await this.page.goto(at(this.web, path).href);
    await this.expectAt(expected);
  }

  async openPanel(key: string, title: string): Promise<Locator> {
    const row = this.page.getByRole("link", { name: new RegExp(title) });
    await row.focus();
    await row.press("Enter");
    const panel = this.page.getByRole("complementary", { name: `Task ${key}` });
    await expect(panel).toBeVisible();
    return panel;
  }

  async closePanel(panel?: Locator, expected?: string): Promise<void> {
    if (panel) {
      await this.page.keyboard.press("Escape");
      await expect(panel).toBeHidden();
      if (expected !== undefined) await this.expectAt(expected);
      return;
    }
    await this.panel().getByRole("button", { name: /Close/u }).click();
    await expect(this.panel()).toHaveCount(0);
  }

  async openList(namespace: string, space: string): Promise<void> {
    const address = at(
      this.web,
      `${encodeURIComponent(namespace)}/${encodeURIComponent(space)}/tasks`,
    );
    await this.page.goto(address.href);
  }

  async expectGroupCount(title: string, count: number): Promise<void> {
    await expect(
      this.page.getByRole("heading", {
        name: new RegExp(`^${title}\\s*${String(count)}(?:\\s|$)`, "u"),
      }),
    ).toBeVisible();
  }

  async openTaskFromList(title: string): Promise<void> {
    await this.page
      .getByRole("link", { name: new RegExp(title, "u") })
      .first()
      .click();
    await expect(this.panel()).toBeVisible();
  }

  panel(): Locator {
    return this.page.getByRole("complementary");
  }

  async openTested(scope: Page | Locator = this.page): Promise<void> {
    await scope.getByRole("tab", { name: /^Tested/u }).click();
  }

  async recordCheckPass(
    what: string,
    stateLine: string,
    scope: Page | Locator = this.page,
  ): Promise<void> {
    await scope
      .getByRole("button", { name: new RegExp(what, "u") })
      .first()
      .click();
    await scope
      .getByRole("button", { name: "Check this", exact: true })
      .click();
    await scope.getByRole("button", { name: "Pass", exact: true }).click();
    await expect(scope.getByText(stateLine, { exact: true })).toBeVisible();
  }

  async expectViewerReadOnly(
    what: string,
    stateLine: string,
    actor: string,
  ): Promise<void> {
    await this.openTested();
    await expect(this.page.getByText(stateLine, { exact: true })).toBeVisible();
    await this.page
      .getByRole("button", { name: new RegExp(what, "u") })
      .first()
      .click();
    await expect(
      this.page.getByText(new RegExp(`${actor}\\s*·\\s*Passed`, "u")).first(),
    ).toBeVisible();
    await expect(
      this.page.getByRole("button", { name: "Check this", exact: true }),
    ).toHaveCount(0);
    await expect(
      this.page.getByRole("button", {
        name: /^(Accept|Request changes|Decline)/u,
      }),
    ).toHaveCount(0);
  }

  async openDeclineDialog(
    title: string,
    reasonOption: string,
  ): Promise<Locator> {
    const inlineDecline = this.page.getByRole("button", {
      name: "Decline…",
      exact: true,
    });
    let scope: Locator;
    if ((await inlineDecline.count()) > 0) {
      await inlineDecline.click();
      scope = this.page.locator("main");
    } else {
      await this.openMenu(title);
      await this.page
        .getByRole("menuitem", { name: "Decline…", exact: true })
        .click();
      scope = this.cancelDialog();
      await expect(scope).toBeVisible();
    }
    await scope.getByRole("combobox", { name: "Reason" }).click();
    await this.page
      .getByRole("option", { name: reasonOption, exact: true })
      .click();
    return scope;
  }

  async requestChanges(
    tag: string,
    reason: string,
    scope: Page | Locator = this.page,
  ): Promise<void> {
    await scope
      .getByRole("button", { name: "Request changes…", exact: true })
      .click();
    const tagButton = scope.getByRole("button", { name: tag, exact: true });
    if (await tagButton.count()) {
      await tagButton.click();
    } else {
      await scope.getByRole("combobox", { name: "Tag (optional)" }).click();
      await this.page.getByRole("option", { name: tag, exact: true }).click();
    }
    await scope.getByRole("textbox").fill(reason);
    await scope
      .getByRole("button", { name: /^(Send|Request) changes$/u })
      .click();
  }

  async selectResultVersion(label: string): Promise<void> {
    await this.page
      .getByRole("combobox", { name: "Result version", exact: true })
      .click();
    await this.page.getByRole("option", { name: label, exact: true }).click();
  }

  async expectNoVerdictsAnywhere(title: string): Promise<void> {
    await expect(
      this.page.getByRole("button", {
        name: /^(Accept|Request changes|Decline)/u,
      }),
    ).toHaveCount(0);
    await this.openMenu(title);
    await expect(
      this.page.getByRole("menuitem", { name: "Copy task link", exact: true }),
    ).toBeVisible();
    await expect(
      this.page.getByRole("menuitem", {
        name: /^(Accept result|Request changes|Decline)/u,
      }),
    ).toHaveCount(0);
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

  async expectWaitingHolds(
    { questionKey, approvalKey }: { questionKey: string; approvalKey: string },
    container: Page | Locator = this.page,
  ): Promise<void> {
    const status = `Waiting on you.*${questionKey} · Question · Asked .* · 1 more request waiting`;
    await expect(container.locator("[data-task-status]").first()).toContainText(
      new RegExp(status),
    );
    await expect(
      container
        .getByRole("definition")
        .filter({ hasText: `${approvalKey} · Approval` }),
    ).toContainText("you");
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

  /** Expects the Details tab to give the result's headline in its agent's words. */
  async expectHeadline(
    agent: string,
    headline: string,
    scope: Page | Locator = this.page,
  ): Promise<void> {
    await scope.getByRole("tab", { name: "Details", exact: true }).click();
    await expect(
      scope.getByRole("definition").filter({ hasText: `${agent} says` }),
    ).toContainText(headline);
  }

  /** Expects the Details tab's closed Next step row to give the result's next step once opened. */
  async expectNextStep(text: string): Promise<void> {
    await this.page.getByRole("tab", { name: "Details", exact: true }).click();
    const row = this.page.getByRole("button", { name: /^Next step/ });
    await row.click();
    await expect(row.locator("xpath=..")).toContainText(text);
  }

  async openFiles(): Promise<void> {
    await this.page.getByRole("tab", { name: "Files", exact: true }).click();
  }

  /** Expects the Files tab to list a file with its summary. */
  async expectFile(name: string, summary: string): Promise<void> {
    const row = this.page.getByRole("listitem").filter({ hasText: name });
    await expect(row).toContainText(summary);
  }

  /** Expects the Files tab's Links to list a link with its host, and its preview to open the address. */
  async expectLink(title: string, address: string): Promise<void> {
    const row = this.page
      .getByRole("region", { name: "Links", exact: true })
      .getByRole("listitem")
      .filter({ hasText: title });
    await expect(row).toContainText(new URL(address).host);
    await row.getByRole("button", { name: title }).first().click();
    const source = this.page.getByRole("link", { name: "Open source" });
    await expect(source).toHaveAttribute("href", address);
    await expect(source).toHaveAttribute("target", "_blank");
  }

  private async openMenu(title: string): Promise<void> {
    await this.page
      .getByRole("button", { name: `More for ${title}`, exact: true })
      .click();
  }

  private cancelItem(): Locator {
    return this.page.getByRole("menuitem", {
      name: "Cancel task…",
      exact: true,
    });
  }

  async expectNoCancel(title: string): Promise<void> {
    await this.openMenu(title);
    await expect(
      this.page.getByRole("menuitem", { name: "Copy task link", exact: true }),
    ).toBeVisible();
    await expect(this.cancelItem()).toHaveCount(0);
  }

  async openCancel(title: string): Promise<Locator> {
    await this.openMenu(title);
    await this.cancelItem().click();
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

  /** The cancel action while no reason is given. */
  blockedCancel(dialog: Locator): Locator {
    return dialog.getByRole("button", {
      name: "Add a reason to cancel",
      exact: true,
    });
  }

  /** The reason step's action once a reason is given. */
  sendReason(dialog: Locator): Locator {
    return dialog.getByRole("button", { name: "Cancel task", exact: true });
  }

  /** Sends the reason, and expects the server's sentence about the task to take the focus. */
  async previewCancel(dialog: Locator, key: string): Promise<void> {
    await this.sendReason(dialog).click();
    await expect(
      dialog.getByText(new RegExp(`^Cancel ${key}\\? Closes the task\\.`, "u")),
    ).toBeFocused();
  }

  /** Closes a refused cancel, which offers no second try. */
  async leaveRefusedCancel(dialog: Locator): Promise<void> {
    await expect(
      dialog.getByRole("button", { name: "Yes, cancel task", exact: true }),
    ).toBeDisabled();
    await this.dismissCancel(dialog);
  }

  async dismissCancel(dialog: Locator): Promise<void> {
    await dialog
      .getByRole("button", { name: "Keep the task", exact: true })
      .click();
    await expect(dialog).toBeHidden();
  }

  async confirmCancel(dialog: Locator): Promise<void> {
    await dialog
      .getByRole("button", { name: "Yes, cancel task", exact: true })
      .click();
  }

  waitingCard(container: Page | Locator = this.page): Locator {
    return container.locator("[data-waiting-card]").first();
  }

  async expectWaitingPager(
    position: number,
    total: number,
    container: Page | Locator = this.page,
  ): Promise<void> {
    await expect(
      this.waitingCard(container).getByText(
        `${String(position)} of ${String(total)}`,
        {
          exact: true,
        },
      ),
    ).toBeVisible();
  }

  async pageWaitingRequest(direction: "next" | "previous"): Promise<void> {
    await this.waitingCard()
      .getByRole("button", {
        name: direction === "next" ? "Next request" : "Previous request",
        exact: true,
      })
      .click();
  }

  async holdQuestionOption(optionLabel: string): Promise<void> {
    const card = this.waitingCard();
    await card
      .getByRole("button", { name: new RegExp(optionLabel, "u") })
      .click();
    await expect(
      card.getByText(new RegExp(`Answered ${optionLabel}`, "u")),
    ).toBeVisible();
    await expect(
      card.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
  }

  async undoHeldQuestion(optionLabel: string): Promise<void> {
    const card = this.waitingCard();
    await card.getByRole("button", { name: "Undo", exact: true }).click();
    await expect(
      card.getByRole("button", { name: new RegExp(optionLabel, "u") }),
    ).toBeVisible();
  }

  async answerQuestionOwnWords(words: string): Promise<void> {
    const card = this.waitingCard();
    await card.getByRole("button", { name: /Write my own answer/u }).click();
    await card.getByRole("textbox").fill(words);
    await card
      .getByRole("button", { name: "Send answer", exact: true })
      .click();
  }

  async approveWaitingRequest(): Promise<void> {
    await this.waitingCard()
      .getByRole("button", { name: "Approve", exact: true })
      .click();
  }

  async declineWaitingRequest(reason: string): Promise<void> {
    const card = this.waitingCard();
    await card.getByRole("button", { name: "Decline…", exact: true }).click();
    await card.getByRole("textbox", { name: "Why decline?" }).fill(reason);
    await card
      .getByRole("button", { name: "Decline approval", exact: true })
      .click();
  }

  async expectReadOnlyWaiting(expectedText: string): Promise<void> {
    const card = this.waitingCard();
    await expect(card).toContainText(expectedText);
    await expect(
      card.getByRole("button", { name: "Approve", exact: true }),
    ).toHaveCount(0);
    await expect(
      card.getByRole("button", { name: "Decline…", exact: true }),
    ).toHaveCount(0);
    await expect(
      card.getByRole("button", { name: /Write my own answer/u }),
    ).toHaveCount(0);
  }

  async expectDecisionConflict(pattern: RegExp | string): Promise<void> {
    await expect(
      this.page.getByRole("region", { name: "Already updated" }),
    ).toContainText(pattern);
  }
}
