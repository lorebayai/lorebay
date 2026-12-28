import type { Page } from "@playwright/test";

import { expect, test, type Session } from "../fixtures";
import {
  createEntry,
  needsWithRefusals,
  openInbox,
  personAt,
  signInNeeds,
  spaceWith,
} from "../flows";
import { KnowledgePage } from "../pages/knowledge";
import { Shell } from "../pages/shell";
import { SignInPage } from "../pages/sign-in";
import { loginOf, type Org, type Person } from "../target";

async function beginDraft(page: Page, web: string, org: Org, session: Session) {
  const name = "Refund Policy";
  const space = await spaceWith(
    session,
    `Drafts ${personAt(org, 0).username}`,
    [[personAt(org, 1), "viewer"]],
  );
  await createEntry(
    session,
    space,
    name,
    "How refunds work.",
    "Original guidance.",
  );
  const knowledge = new KnowledgePage(page, web);
  await page.goto(knowledge.address(org.slug, space.slug, name).href);
  await knowledge.openEntryAction(name, "Edit entry");
  return { knowledge, body: await knowledge.write() };
}

async function signBackIn(page: Page, web: string, person: Person) {
  const link = page.getByRole("link", { name: "Sign in to send." });
  await expect(link).toBeVisible();
  const [signInTab] = await Promise.all([
    page.context().waitForEvent("page"),
    link.click(),
  ]);
  await new SignInPage(signInTab, web).submit(loginOf(person), person.password);
  await expect(signInTab).not.toHaveURL(/\/sign-in(?:\?|$)/u);
  await page.bringToFront();
}

async function replaceSignIn(
  draftTab: Page,
  web: string,
  author: Person,
  replacement: Person,
  draft: string,
) {
  const checked = Promise.withResolvers<void>();
  const deliver = Promise.withResolvers<void>();
  let keepNext = true;
  let revealed = false;
  await draftTab.exposeFunction("reportDraftRestored", () => {
    revealed = true;
  });
  await draftTab.evaluate((words) => {
    const report = (
      window as Window & { reportDraftRestored?: () => Promise<void> }
    ).reportDraftRestored;
    if (!report) throw new Error("The draft observer is unavailable.");
    new MutationObserver(() => {
      if (
        [...document.querySelectorAll("textarea")].some(
          (field) => field.value === words && field.checkVisibility(),
        )
      )
        void report();
    }).observe(document.documentElement, {
      attributes: true,
      childList: true,
      subtree: true,
    });
  }, draft);
  await draftTab.route(
    (url) =>
      url.pathname.endsWith("/web/counts") &&
      !url.searchParams.has("namespace"),
    async (route) => {
      if (!keepNext) return route.continue();
      const response = await route.fetch();
      if (response.status() !== 204 || !keepNext)
        return route.fulfill({ response });
      keepNext = false;
      checked.resolve();
      await deliver.promise;
      // Sign-in replacement can cancel the old check before its response arrives.
      await route.fulfill({ response }).catch(() => undefined);
    },
  );
  try {
    await signBackIn(draftTab, web, author);
    await checked.promise;
    const other = await draftTab.context().newPage();
    await new SignInPage(other, web).signIn(
      loginOf(replacement),
      replacement.password,
    );
  } finally {
    deliver.resolve();
  }
  return () => expect(revealed).toBe(false);
}

for (const samePerson of [true, false]) {
  test(`core/spaces/knowledge: ${samePerson ? "Send my kept draft after signing in again" : "Drop the kept draft when another person signs in"}`, async ({
    target,
    discovery,
    page,
    signIn,
  }) => {
    const org = await target.makeOrg(2);
    if (
      !(await needsWithRefusals(
        { discovery, page, org },
        ...signInNeeds,
        "surface.web_api",
        "surface.space_pages",
        "surface.inbox",
      ))
    )
      return;
    const person = personAt(org, 0);
    const session = await signIn(org, person);
    const web = org.web ?? discovery.bases.web;
    const draftTab = await session.page.context().newPage();
    const { knowledge, body } = await beginDraft(draftTab, web, org, session);
    const draft = "Refund the original payment method.";
    await body.fill(draft);

    await openInbox(session.page, web, org.slug, org.name);
    await new Shell(session.page, web).signOut();
    await expect(body).toBeHidden();
    if (samePerson) {
      await signBackIn(draftTab, web, person);
      await expect(body).toBeVisible({ timeout: 60_000 });
      await expect(body).toHaveValue(draft);
      await knowledge.submit("Publish");
      await knowledge.expectEntryText(draft);
    } else {
      const neverRevealed = await replaceSignIn(
        draftTab,
        web,
        person,
        personAt(org, 1),
        draft,
      );
      await expect(
        draftTab
          .getByRole("article")
          .getByText("Original guidance.", { exact: true }),
      ).toBeVisible({ timeout: 60_000 });
      await expect(
        draftTab.getByRole("link", { name: "Sign in to send." }),
      ).toHaveCount(0, { timeout: 60_000 });
      await expect(body).toHaveCount(0);
      await expect(draftTab.getByText(draft)).toHaveCount(0);
      neverRevealed();
    }
  });
}
