import { expect, type Locator, type Page } from "@playwright/test";

import { at } from "../address";

/** Page helpers for the focused request page (`…/requests/[key]`) and `?request=` drawer. */
export class FocusedRequestPage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  requestAddress(org: string, space: string, key: string): URL {
    return at(this.web, `${org}/${space}/requests/${key}`);
  }

  namespaceRequestAddress(org: string, requestRef: string): URL {
    const url = at(this.web, org);
    url.searchParams.set("request", requestRef);
    return url;
  }

  drawer(): Locator {
    return this.page.getByRole("dialog");
  }

  scope(inDrawer: boolean): Locator | Page {
    return inDrawer ? this.drawer() : this.page;
  }

  async openSpaceRequest(
    org: string,
    space: string,
    key: string,
  ): Promise<void> {
    await this.page.goto(this.requestAddress(org, space, key).href);
  }

  async expectRedirectToTaskRequest(
    org: string,
    space: string,
    taskKey: string,
    requestKey: string,
  ): Promise<void> {
    const expected = at(this.web, `${org}/${space}/tasks/${taskKey}`);
    expected.searchParams.set("request", requestKey);
    await expect(this.page).toHaveURL(expected.href);
    await expect(this.drawer()).toBeVisible();
  }

  async closeDrawer(): Promise<void> {
    await this.drawer()
      .getByRole("button", { name: "Close", exact: true })
      .click();
    await expect(this.drawer()).toHaveCount(0);
  }

  async pressEscapeToCloseDrawer(): Promise<void> {
    await this.page.keyboard.press("Escape");
    await expect(this.drawer()).toHaveCount(0);
  }

  async holdQuestionOption(
    optionLabel: string,
    inDrawer = true,
  ): Promise<void> {
    const surface = this.scope(inDrawer);
    const pattern = new RegExp(
      optionLabel.replace(/[.*+?^${}()|[\]\\]/gu, "\\$&"),
      "i",
    );
    await surface.getByRole("button", { name: pattern }).click();
    await expect(
      surface.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
  }

  async undoHeldQuestion(inDrawer = true): Promise<void> {
    const surface = this.scope(inDrawer);
    await surface.getByRole("button", { name: "Undo", exact: true }).click();
    await expect(
      surface.getByRole("button", { name: "Undo", exact: true }),
    ).toHaveCount(0);
  }

  async answerInOwnWords(words: string, inDrawer = true): Promise<void> {
    const surface = this.scope(inDrawer);
    await surface.getByRole("button", { name: /Write my own answer/i }).click();
    await surface.getByRole("textbox").fill(words);
    await surface
      .getByRole("button", { name: "Send answer", exact: true })
      .click();
    await expect(surface.getByText(words)).toBeVisible();
  }

  async approve(inDrawer = true): Promise<void> {
    const surface = this.scope(inDrawer);
    await surface.getByRole("button", { name: "Approve", exact: true }).click();
    await expect(surface.getByText(/Approved/i)).toBeVisible();
  }

  async decline(reason: string, inDrawer = true): Promise<void> {
    const surface = this.scope(inDrawer);
    await surface
      .getByRole("button", { name: "Decline…", exact: true })
      .click();
    await surface.getByRole("textbox", { name: "Why decline?" }).fill(reason);
    await surface
      .getByRole("button", { name: /Decline approval|Decline payment/i })
      .click();
    await expect(surface.getByText(/Declined/i)).toBeVisible();
  }

  async expectReadOnly(
    expectedQuestion: string,
    inDrawer = true,
  ): Promise<void> {
    const surface = this.scope(inDrawer);
    await expect(surface.getByText(expectedQuestion)).toBeVisible();
    await expect(
      surface.getByRole("button", { name: "Approve", exact: true }),
    ).toHaveCount(0);
    await expect(
      surface.getByRole("button", { name: "Decline…", exact: true }),
    ).toHaveCount(0);
    await expect(
      surface.getByRole("button", { name: /Write my own answer/i }),
    ).toHaveCount(0);
  }
}
