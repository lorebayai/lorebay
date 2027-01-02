import { expect, type Locator, type Page, type Route } from "@playwright/test";

import { at } from "../address";

const hasMarkdownSyntax = (text: string) =>
  /(?:^|\n)(?:#{1,6}\s|[-*]\s|\d+[.)]\s|>\s|```|\|)|[*_`[\]]|~~/.test(text);

/** A space's Knowledge pages: landing, folders, entries, revisions, history and editor. */
export class KnowledgePage {
  constructor(
    private readonly page: Page,
    private readonly web: string,
  ) {}

  address(org: string, space: string, ...segments: string[]): URL {
    const suffix = segments.length
      ? `/${segments.map(encodeURIComponent).join("/")}`
      : "";
    return at(this.web, `${org}/${space}/knowledge${suffix}`);
  }

  async openLanding(org: string, space: string): Promise<void> {
    await this.page.goto(this.address(org, space).href);
    await expect(
      this.page.getByRole("heading", { name: "Knowledge", exact: true }),
    ).toBeVisible();
    // The loading skeleton draws this heading too, without any controls.
    await expect(
      this.page.locator('[data-page="knowledge-entry"][aria-busy="true"]'),
    ).toHaveCount(0);
  }

  async openFolder(name: string, expectedSlug: string): Promise<void> {
    await this.page
      .getByRole("link", { name: new RegExp(`^${name}\\b`) })
      .first()
      .click();
    await expect(this.page).toHaveURL(
      new RegExp(`/knowledge/${expectedSlug}$`),
    );
  }

  async openEntry(name: string, expectedPath: string): Promise<void> {
    await this.page
      .getByRole("link", { name: new RegExp(`^${name}\\b`) })
      .first()
      .click();
    await expect(this.page).toHaveURL(
      new RegExp(`/knowledge/${expectedPath}$`),
    );
  }

  async openEntryVersion(
    org: string,
    space: string,
    path: string,
    version: number,
  ): Promise<void> {
    const url = this.address(org, space, ...path.split("/"));
    url.searchParams.set("r", String(version));
    await this.page.goto(url.href);
  }

  async expectEntryText(text: string): Promise<void> {
    await expect(
      this.page.getByRole("article").getByText(text, { exact: true }),
    ).toBeVisible();
  }

  entryMoreButton(entryName: string): Locator {
    return this.page.getByRole("button", {
      name: `More for \u2068${entryName}\u2069`,
      exact: true,
    });
  }

  async openEntryAction(entryName: string, action: string): Promise<void> {
    await this.entryMoreButton(entryName).click();
    await this.page
      .getByRole("menuitem", { name: action, exact: true })
      .or(
        this.page
          .getByRole("dialog", { name: /^More\b/ })
          .getByRole("button", { name: action, exact: true }),
      )
      .click();
  }

  async openErase(entryName: string) {
    await this.openEntryAction(entryName, "Erase for good");
    const sheet = this.page.getByRole("alertdialog", {
      name: "Erase for good?",
    });
    return {
      sheet,
      typedName: sheet.getByRole("textbox"),
      erase: sheet.getByRole("button", {
        name: "Erase for good",
        exact: true,
      }),
    };
  }

  async editEntry(entryName: string): Promise<void> {
    const edit = this.page.getByRole("button", { name: "Edit", exact: true });
    await expect(
      edit.or(this.entryMoreButton(entryName)).first(),
    ).toBeVisible();
    if (await edit.isVisible()) await edit.click();
    else await this.openEntryAction(entryName, "Edit");
  }

  async editBody(
    entryName: string,
    body: string,
    submitLabel: "Publish" | "Send for approval",
  ): Promise<void> {
    await this.editEntry(entryName);
    if (hasMarkdownSyntax(body)) await this.switchToMarkdown();
    const field = this.write();
    await field.fill(body);
    await this.submit(submitLabel);
  }

  /** Switches the open editor to raw Markdown mode through its options menu. */
  async switchToMarkdown(): Promise<void> {
    await this.page
      .getByRole("button", { name: "Editor options", exact: true })
      .click();
    const markdown = this.page.getByRole("button", {
      name: "Markdown",
      exact: true,
    });
    if ((await markdown.getAttribute("aria-pressed")) !== "true") {
      await markdown.click();
    } else {
      await this.page.keyboard.press("Escape");
    }
  }

  /** Asserts the editor body text in either formatted or Markdown mode. */
  async expectBodyText(body: Locator, text: string): Promise<void> {
    const tag = await body.evaluate((el) => el.tagName.toLowerCase());
    if (tag === "textarea" || tag === "input") {
      await expect(body).toHaveValue(text);
    } else {
      await expect(body).toHaveText(text);
    }
  }

  /** Returns the open editor's Body field. */
  write(): Locator {
    return this.page.getByRole("textbox", { name: "Body" });
  }

  /** Starts a new entry from the landing page and returns its body field. */
  async startEntry(title: string, body: string): Promise<Locator> {
    const create = this.page.getByRole("button", {
      name: "New entry",
      exact: true,
    });
    const more = this.page.getByRole("button", { name: "More for Knowledge" });
    await expect(create.or(more).first()).toBeVisible();
    if (await create.isVisible()) await create.click();
    else {
      await more.click();
      await this.page
        .getByRole("menuitem", { name: "New entry", exact: true })
        .click();
    }
    const folder = this.page.getByRole("combobox", { name: "Folder" });
    if (
      (await folder.isVisible()) &&
      (await folder.textContent())?.includes("Choose a folder")
    ) {
      await folder.click();
      await this.page
        .getByRole("option", { name: "Knowledge", exact: true })
        .click();
    }
    await this.page.getByRole("textbox", { name: "Title" }).fill(title);
    await this.page
      .getByRole("textbox", { name: "In one sentence" })
      .fill(title);
    if (hasMarkdownSyntax(body)) await this.switchToMarkdown();
    const field = this.write();
    await field.fill(body);
    return field;
  }

  /** Submits the open editor and returns its confirmation, which stays open when the write fails. */
  async submit(label: "Publish" | "Send for approval"): Promise<Locator> {
    await this.page.getByRole("button", { name: label, exact: true }).click();
    const name = label === "Publish" ? "Publish?" : "Ask for approval?";
    const confirm = this.page
      .getByRole("region", { name, exact: true })
      .or(this.page.getByRole("alertdialog", { name, exact: true }))
      .or(this.page.getByRole("dialog", { name, exact: true }));
    await confirm
      .getByRole("button", {
        name: label === "Publish" ? label : "Ask for approval",
        exact: true,
      })
      .click();
    return confirm;
  }

  async withHeldPublish(
    entryName: string,
    check: (confirmation: Locator) => Promise<void>,
  ): Promise<void> {
    const address = this.page.url();
    const release = Promise.withResolvers<undefined>();
    const hold = async (route: Route) => {
      if (route.request().method() === "POST") await release.promise;
      await route.continue();
    };
    await this.page.route(address, hold);
    try {
      await check(await this.submit("Publish"));
      release.resolve(undefined);
      await expect(this.entryMoreButton(entryName)).toBeVisible();
    } finally {
      release.resolve(undefined);
      await this.page.unrouteAll({ behavior: "wait" });
    }
  }

  async openHistory(entryName: string): Promise<void> {
    const versions = this.page.getByRole("button", {
      name: /^Versions( [\d,]+)?$/,
    });
    await expect(
      versions.or(this.entryMoreButton(entryName)).first(),
    ).toBeVisible();
    if (await versions.isVisible()) await versions.click();
    else await this.openEntryAction(entryName, "Versions");
    await expect(this.page).toHaveURL(/\/history$/);
    await expect(
      this.page.getByText("Versions", { exact: true }).first(),
    ).toBeVisible();
  }

  requestAddress(org: string, space: string, key: string): URL {
    return at(this.web, `${org}/${space}/requests/${key}`);
  }

  reviewAddress(org: string, space: string): URL {
    const url = this.address(org, space);
    url.searchParams.set("view", "review");
    return url;
  }

  async openReview(org: string, space: string): Promise<void> {
    await this.page.goto(this.reviewAddress(org, space).href);
    await expect(
      this.page.getByRole("heading", { name: "Review", exact: true }),
    ).toBeVisible();
  }

  async openReviewRow(label: string): Promise<void> {
    const escaped = label.replace(/[.*+?^${}()|[\]\\]/gu, "\\$&");
    await this.page
      .getByRole("button", { name: new RegExp(`^${escaped}(?:\\s|$)`, "u") })
      .click();
  }

  async moveToNewFolder(
    entryName: string,
    folderName: string,
    fromFolder?: string,
  ): Promise<void> {
    await this.editEntry(entryName);
    await this.page
      .getByRole("button", { name: "Editor options", exact: true })
      .click();
    await this.page.getByRole("combobox", { name: /^Folder\b/ }).click();
    await this.page
      .getByRole("option", { name: "New folder…", exact: true })
      .click();
    await this.page
      .getByRole("textbox", { name: "New folder name", exact: true })
      .fill(folderName);
    await this.page
      .getByRole("button", { name: "Use folder", exact: true })
      .click();
    await this.page
      .getByRole("button", { name: "Publish", exact: true })
      .click();
    const confirm = this.page
      .getByRole("dialog", { name: "Publish?", exact: true })
      .or(
        this.page.getByRole("alertdialog", {
          name: "Publish?",
          exact: true,
        }),
      );
    if (fromFolder) {
      await expect(
        confirm.getByText(`Moves from ${fromFolder} to ${folderName}`, {
          exact: true,
        }),
      ).toBeVisible();
    }
    await confirm.getByRole("button", { name: "Publish", exact: true }).click();
  }

  async restoreFromHistory(entryName: string, version: number): Promise<void> {
    await this.openHistory(entryName);
    await this.page
      .getByRole("button", { name: new RegExp(`\\bv${String(version)}\\b`) })
      .click();
    await this.page
      .getByRole("button", { name: /^(Use this version again|Restore)$/ })
      .click();
    const confirm = this.page
      .getByRole("dialog", { name: "Restore this version?", exact: true })
      .or(
        this.page.getByRole("alertdialog", {
          name: "Restore this version?",
          exact: true,
        }),
      );
    await confirm.getByRole("button", { name: "Restore", exact: true }).click();
  }

  async removeEntry(entryName: string): Promise<void> {
    await this.openEntryAction(entryName, "Remove entry");
    await this.page
      .getByRole("alertdialog", { name: "Remove this entry?", exact: true })
      .getByRole("button", { name: "Remove", exact: true })
      .click();
  }

  async declineWithReason(reason: string): Promise<void> {
    await this.page
      .getByRole("button", { name: "Decline", exact: true })
      .click();
    const dialog = this.page.getByRole("dialog", {
      name: "Decline this change?",
      exact: true,
    });
    await dialog.getByRole("button", { name: reason, exact: true }).click();
    await dialog.getByRole("button", { name: "Decline", exact: true }).click();
  }

  async expectNoEdit(entryName: string): Promise<void> {
    await expect(
      this.page.getByRole("button", { name: "New entry", exact: true }),
    ).toHaveCount(0);
    await expect(
      this.page.getByRole("button", { name: "Edit", exact: true }),
    ).toHaveCount(0);
    await this.entryMoreButton(entryName).click();
    await expect(
      this.page.getByRole("menuitem", { name: "Edit", exact: true }),
    ).toHaveCount(0);
    await this.page.keyboard.press("Escape");
  }

  async expectArchivedEditBlocked(spaceName: string): Promise<void> {
    await expect(
      this.page.getByText(
        `\u2068${spaceName}\u2069 is archived, so this can’t be published.`,
        { exact: true },
      ),
    ).toBeVisible();
    await expect(
      this.page.getByRole("button", { name: "Publish", exact: true }),
    ).toBeDisabled();
  }

  async expectPublishEnabled(): Promise<void> {
    await expect(
      this.page.getByRole("button", { name: "Publish", exact: true }),
    ).toBeEnabled();
  }
}
