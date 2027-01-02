import { expect, type Locator, type Page } from "@playwright/test";

import { at, sameAddress } from "../address";

/** A task's page in a space, with its history and cancel dialog. */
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

  async openLive(namespace: string, space: string, key: string): Promise<void> {
    const address = at(
      this.web,
      `${encodeURIComponent(namespace)}/${encodeURIComponent(space)}/tasks/${encodeURIComponent(key)}/live`,
    );
    await this.page.goto(address.href);
  }

  async chooseLiveView(mode: "Outline" | "Canvas"): Promise<void> {
    const radio = this.page.getByRole("radio", { name: mode });
    if ((await radio.isVisible()) && !(await radio.isChecked())) {
      await radio.click();
    }
  }

  /** Expects the person among the faces of those looking, within ten seconds. */
  async expectLooking(name: string): Promise<void> {
    const faces = this.page.getByRole("button", { name: /looking$/u });
    await expect(async () => {
      await faces.click();
      await expect(
        this.page
          .getByRole("list", { name: "People" })
          .getByRole("listitem")
          .filter({ hasText: name }),
      ).toBeVisible({ timeout: 1000 });
    }).toPass({ timeout: 10_000 });
    await this.page.keyboard.press("Escape");
  }

  async expectLiveCheckpoint(headline: string): Promise<void> {
    await expect(
      this.page.getByText(headline, { exact: true }).first(),
    ).toBeVisible();
  }

  /** Expects every headline in the finished run's outline, and nothing still live. */
  async expectWholeOutline(headlines: readonly string[]): Promise<void> {
    const outline = this.page.getByRole("region", { name: "Task outline" });
    if (!(await outline.isVisible()))
      await this.page.getByRole("radio", { name: "Outline" }).click();
    const more = outline.getByRole("button", { name: /more chapters?$/iu });
    for (const headline of headlines) {
      const chapter = outline.getByText(headline, { exact: true }).first();
      await expect(chapter.or(more).first()).toBeVisible();
      while (!(await chapter.isVisible())) {
        const label = await more.textContent();
        await more.click();
        await expect(chapter.or(more).first()).not.toHaveText(label ?? "");
      }
    }
    await expect(this.page.getByText("Now", { exact: true })).toHaveCount(0);
  }

  async openAt(path: string, expected = path): Promise<void> {
    await this.page.goto(at(this.web, path).href);
    await this.expectAt(expected);
  }

  async openList(namespace: string, space: string): Promise<void> {
    const address = at(
      this.web,
      `${encodeURIComponent(namespace)}/${encodeURIComponent(space)}/tasks`,
    );
    await this.page.goto(address.href);
  }

  async openTested(scope: Page | Locator = this.page): Promise<Locator> {
    const inline = scope
      .locator("[data-result-checks], [data-result-decision-bar]")
      .getByRole("button", { name: /checked|not run|claimed pass|failed/iu })
      .first();
    await expect(inline).toBeVisible();
    if ((await inline.getAttribute("aria-expanded")) !== "true") {
      await inline.click();
    }
    const panelId = await inline.getAttribute("aria-controls");
    const panel = panelId
      ? this.page.locator(`[id="${panelId}"]`)
      : scope.locator("[data-result-decision-bar]");
    await expect(panel).toBeVisible();
    return panel;
  }

  async closePopover(popover: Locator): Promise<void> {
    const role = await popover.getAttribute("role");
    if (role === "dialog") {
      await this.page.keyboard.press("Escape");
      await expect(popover).toBeHidden();
      return;
    }
    const id = await popover.getAttribute("id");
    if (id) {
      await this.page.locator(`[aria-controls="${id}"]`).click();
      await expect(popover).toBeHidden();
    }
  }

  async recordCheckPass(
    checkWhat: string,
    expectedMeta: string,
    scope: Page | Locator = this.page,
  ): Promise<void> {
    const wordsSheet = scope.locator("[data-result-review-sheet]");
    const legacy = scope.locator(
      "[data-result-checks], [data-result-decision-bar]",
    );
    await expect(wordsSheet.or(legacy).first()).toBeVisible();
    if (await wordsSheet.isVisible()) {
      await wordsSheet
        .getByRole("button", { name: new RegExp(checkWhat, "u") })
        .first()
        .click();
      const checkView = scope.locator("[data-check-review]");
      await checkView
        .getByRole("button", { name: "Pass", exact: true })
        .click();
      const noteField = checkView.getByRole("textbox", {
        name: "What did you see?",
      });
      await expect(noteField.or(wordsSheet).first()).toBeVisible();
      if (await noteField.isVisible()) {
        await noteField.fill(expectedMeta);
        await checkView
          .getByRole("button", { name: "Pass check", exact: true })
          .click();
      }
      await expect(wordsSheet).toBeVisible();
      await expect(
        wordsSheet.getByRole("button", { name: new RegExp(checkWhat, "u") }),
      ).toContainText(/You passed it/u);
      return;
    }
    const container = await this.openTested(scope);
    await container
      .getByRole("button", { name: new RegExp(checkWhat, "u") })
      .first()
      .click();
    await container
      .getByRole("button", { name: "Check this", exact: true })
      .click();
    await container.getByRole("button", { name: "Pass", exact: true }).click();
    await expect(
      container.getByText(expectedMeta, { exact: true }),
    ).toBeVisible();
    await this.closePopover(container);
    await expect(
      scope.getByRole("button", { name: /^(?:Tested,\s+)?1 of \d+ checked$/u }),
    ).toBeVisible();
  }

  async expectViewerCheckReadOnly(
    checkWhat: string,
    expectedMeta: string,
    checkerName: string,
  ): Promise<void> {
    const popover = await this.openTested();
    await expect(
      popover.getByText(expectedMeta, { exact: true }),
    ).toBeVisible();
    await popover
      .getByRole("button", { name: new RegExp(checkWhat, "u") })
      .first()
      .click();
    await expect(
      popover.getByText(new RegExp(`${checkerName}\\s*·\\s*Passed`, "u")),
    ).toBeVisible();
    await expect(
      popover.getByRole("button", { name: "Check this", exact: true }),
    ).toHaveCount(0);
    await this.closePopover(popover);
  }

  async openReviewSheet(
    version: number,
    scope: Page | Locator = this.page,
  ): Promise<Locator> {
    const review = scope.getByRole("button", { name: "Review", exact: true });
    if (await review.isVisible()) await review.click();
    else {
      await this.page.locator("[data-task-menu]").first().click();
      await this.page
        .getByRole("menuitem", { name: "Review", exact: true })
        .click();
    }
    const sheet = this.page.getByRole("dialog", {
      name: `Review version ${String(version)}`,
      exact: true,
    });
    await expect(sheet).toBeVisible();
    return sheet;
  }

  async openMenuReviewSheet(title: string, version: number): Promise<Locator> {
    await this.openMenu(title);
    await this.page
      .getByRole("menuitem", { name: "Review", exact: true })
      .click();
    const sheet = this.page.getByRole("dialog", {
      name: `Review version ${String(version)}`,
      exact: true,
    });
    await expect(sheet).toBeVisible();
    return sheet;
  }

  async requestChanges(
    version: number,
    tag: string,
    reason: string,
    scope: Page | Locator = this.page,
  ): Promise<void> {
    const askButton = scope.getByRole("button", {
      name: "Ask for changes",
      exact: true,
    });
    let sheet: Locator;
    if (await askButton.isVisible()) {
      await askButton.click();
      sheet = this.page.getByRole("dialog", {
        name: "Ask for changes",
        exact: true,
      });
      await expect(sheet).toBeVisible();
    } else {
      sheet = await this.openReviewSheet(version, scope);
      await sheet
        .getByRole("radio", { name: "Ask for changes", exact: true })
        .click();
    }
    await sheet.getByRole("button", { name: tag, exact: true }).click();
    await sheet
      .getByRole("textbox", { name: "What should change?", exact: true })
      .fill(reason);
    await sheet.getByRole("button", { name: "Ask for changes" }).click();
    await expect(sheet).toBeHidden();
  }

  async acceptVersion(
    version: number,
    scope: Page | Locator = this.page,
  ): Promise<void> {
    const wordsSheet = scope.locator("[data-result-review-sheet]");
    const bar = scope.locator("[data-result-decision-bar]");
    await expect(
      wordsSheet.or(bar).or(scope.locator("[data-task-view]")).first(),
    ).toBeVisible();
    if (await wordsSheet.isVisible()) {
      const readRest = wordsSheet.getByRole("button", {
        name: "Read the rest",
        exact: true,
      });
      let sawUnread = false;
      for (let step = 0; step < 20 && (await readRest.isVisible()); step++) {
        sawUnread = true;
        await readRest.click();
      }
      if (sawUnread) {
        // Respect the accidental-press guard after revealing the end of a long result.
        await this.page.waitForTimeout(650);
      }
      await wordsSheet
        .getByRole("button", { name: "Looks good", exact: true })
        .click();
      await expect(
        wordsSheet.getByRole("button", {
          name: /^(?:Looks good|Read the rest|Ask for changes)/u,
        }),
      ).toHaveCount(0);
      return;
    }
    if (await bar.isVisible()) {
      const readRest = bar.getByRole("button", {
        name: "Read the rest",
        exact: true,
      });
      for (let step = 0; step < 20 && (await readRest.isVisible()); step++) {
        await readRest.click();
      }
      await bar
        .getByRole("button", { name: "Looks good", exact: true })
        .click();
      await expect(
        bar.getByRole("button", {
          name: /^(?:Looks good|Read the rest|Ask for changes)/u,
        }),
      ).toHaveCount(0);
      return;
    }
    const sheet = await this.openReviewSheet(version, scope);
    const name = "Looks good";
    await sheet.getByRole("radio", { name, exact: true }).click();
    await sheet.getByRole("button", { name, exact: true }).click();
    await expect(sheet).toBeHidden();
  }

  async declineVersion(
    version: number,
    reasonChip: string,
    scope: Page | Locator = this.page,
  ): Promise<void> {
    const wordsSheet = scope.locator("[data-result-review-sheet]");
    const bar = scope.locator("[data-result-decision-bar]");
    await expect(
      wordsSheet.or(bar).or(scope.locator("[data-task-view]")).first(),
    ).toBeVisible();
    if (await wordsSheet.isVisible()) {
      await wordsSheet
        .getByRole("button", { name: "Decline", exact: true })
        .click();
      const dialog = scope.getByRole("dialog");
      await expect(dialog).toBeVisible();
      await dialog
        .getByRole("button", { name: reasonChip, exact: true })
        .click();
      await dialog
        .getByRole("button", { name: "Decline", exact: true })
        .click();
      await expect(dialog).toBeHidden();
      return;
    }
    const sheet = await this.openReviewSheet(version, scope);
    await sheet.getByRole("radio", { name: "Decline", exact: true }).click();
    await sheet.getByRole("button", { name: reasonChip, exact: true }).click();
    await sheet.getByRole("button", { name: "Decline", exact: true }).click();
    await expect(sheet).toBeHidden();
  }

  async openVersions(currentLabel: string): Promise<Locator> {
    await this.page
      .getByRole("button", { name: currentLabel, exact: true })
      .click();
    const popover = this.page.getByRole("dialog", {
      name: "Versions",
      exact: true,
    });
    await expect(popover).toBeVisible();
    return popover;
  }

  async openDetails(): Promise<Locator> {
    const seeDetails = this.page.getByRole("button", {
      name: "See details",
      exact: true,
    });
    if (await seeDetails.isVisible()) {
      await seeDetails.click();
      const drawer = this.page.getByRole("dialog", {
        name: "Details",
        exact: true,
      });
      await expect(drawer).toBeVisible();
      return drawer;
    }
    const toggle = this.page.getByRole("button", {
      name: "Details",
      exact: true,
    });
    const controls = await toggle.getAttribute("aria-controls");
    if (!controls) {
      throw new Error("Details toggle is missing aria-controls.");
    }
    if ((await toggle.getAttribute("aria-expanded")) !== "true") {
      await toggle.click();
    }
    const panel = this.page.locator(`[id="${controls}"]`);
    await expect(panel).toBeVisible();
    return panel;
  }

  async closeDetails(drawer: Locator): Promise<void> {
    await this.page.keyboard.press("Escape");
    await expect(drawer).toBeHidden();
  }

  async expectNoVerdictsAnywhere(title: string): Promise<void> {
    await expect(
      this.page.getByRole("button", {
        name: /^(Review(?:\s+(?:version|latest)|$)|Accept|Looks good|Read the rest|Ask for changes|Request changes|Decline)/u,
      }),
    ).toHaveCount(0);
    await this.openMenu(title);
    await expect(
      this.page.getByRole("menuitem", { name: "Copy task link", exact: true }),
    ).toBeVisible();
    await expect(
      this.page.getByRole("menuitem", {
        name: /^(Review(?:\s+(?:version|latest)|$)|Accept result|Ask for changes|Request changes|Decline)/u,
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
    const status = `Waiting on \u2068you\u2069.*${questionKey} · Question · Asked .* · 1 more request waiting`;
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

  async openHistory(_title: string, count: number): Promise<void> {
    const activity = this.page.getByRole("button", {
      name: new RegExp(`^Activity(?:\\s|\\u00b7)+${String(count)}$`),
    });
    await activity.click();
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
    // The logo of the agent's tool may stand between the name and "says".
    await expect(
      this.page.getByText(new RegExp(`^${agent}\\b.*\\bsays$`)),
    ).toBeVisible();
    await expect(this.page.getByText(headline, { exact: true })).toBeVisible();
  }

  async expectCurrentChapter(headline: string): Promise<void> {
    await expect(this.chapters().locator('[aria-current="step"]')).toHaveText(
      headline,
    );
  }

  async nextChapter(): Promise<void> {
    await this.chapters()
      .getByRole("button", { name: "Next chapter", exact: true })
      .click();
  }

  private async openMenu(title: string): Promise<void> {
    await this.page
      .getByRole("button", {
        name: `More for \u2068${title}\u2069`,
        exact: true,
      })
      .click();
  }

  async sendOffer(
    title: string,
    username: string,
    note: string,
  ): Promise<void> {
    await this.openMenu(title);
    await this.page.getByRole("menuitem", { name: "Give to someone…" }).click();
    await this.page
      .getByRole("button", { name: "Choose a person", exact: true })
      .click();
    await this.page
      .getByRole("option")
      .filter({ hasText: `@${username}` })
      .click();
    await this.page
      .getByRole("textbox", { name: "Note (optional)" })
      .fill(note);
    await this.page.getByRole("button", { name: "Send offer" }).click();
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

  /** Closes a refused cancel, which offers no second try. */
  async leaveRefusedCancel(dialog: Locator): Promise<void> {
    await expect(this.sendReason(dialog)).toBeDisabled();
    await this.dismissCancel(dialog);
  }

  async dismissCancel(dialog: Locator): Promise<void> {
    await dialog
      .getByRole("button", { name: "Keep the task", exact: true })
      .click();
    await expect(dialog).toBeHidden();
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
    await card.getByRole("button", { name: /Write another answer/u }).click();
    await card.getByRole("textbox").fill(words);
    await card.getByRole("button", { name: "Send", exact: true }).click();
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
      card.getByRole("button", { name: /Write another answer/u }),
    ).toHaveCount(0);
  }

  async expectDecisionConflict(pattern: RegExp | string): Promise<void> {
    await expect(
      this.page.getByRole("region", { name: "Already updated" }),
    ).toContainText(pattern);
  }
}
