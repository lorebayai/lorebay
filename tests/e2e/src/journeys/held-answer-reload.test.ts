import { expect } from "@playwright/test";

import { test } from "../fixtures";
import { toolWrite } from "../flows";
import { InboxPage } from "../pages/inbox";
import { setupHeldAnswerInbox, undoButton } from "./held-answer-setup";

test("web/catch-up/inbox: held Not me rows stay held across reload, selection, and paired Undo", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const ctx = await setupHeldAnswerInbox({
    target,
    discovery,
    page,
    signIn,
    connect,
    needsInbox: () => test.needs("surface.inbox"),
    questions: [
      "Should Scout ship the release?",
      "Should Scout update the changelog?",
    ],
  });
  if (!ctx) return;
  const { org, web, tab, relay, asked, optionsOf, inbox, pane } = ctx;
  const second = asked[1];
  if (!second) throw new Error("Expected second question");
  const secondOpts = await optionsOf(second.key);
  await toolWrite(relay, "answer_request", {
    request_id: second.id,
    option: secondOpts[0]?.id,
    quote: "Ship it.",
  });
  const openResolved = async () => {
    const toggle = tab.getByRole("button", { name: /^Resolved/u });
    if ((await toggle.getAttribute("aria-expanded")) !== "true")
      await toggle.click();
    return tab
      .locator("[data-queue-row]")
      .filter({ hasText: "Should Scout update the changelog?" })
      .first()
      .locator("..");
  };

  await test.step("switching selection keeps a newly accepted Not me hold and Undo", async () => {
    await inbox.open(org.slug, "waiting");
    const resolvedRow = await openResolved();
    await resolvedRow.locator("[data-queue-row]").click();
    await pane.getByRole("button", { name: "Not me", exact: true }).click();
    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
    await inbox.select("Should Scout ship the release?");
    await expect(resolvedRow).toContainText("Taken back");
    await expect(undoButton(resolvedRow)).toBeVisible();
    await undoButton(resolvedRow).click();
    await expect(undoButton(resolvedRow)).toBeHidden();
    await expect(resolvedRow).toContainText("Ship it");
  });

  await test.step("undoing a relay notification in All clears both rows, including on reload", async () => {
    await inbox.open(org.slug, "waiting");
    await (await openResolved()).locator("[data-queue-row]").click();
    await pane.getByRole("button", { name: "Not me", exact: true }).click();
    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
    await inbox.open(org.slug, "all");
    const noticeRow = tab
      .locator("li")
      .filter({ hasText: "recorded your answer" })
      .first();
    const requestRow = tab
      .locator("li")
      .filter({ hasText: "Should Scout update the changelog?" })
      .first();
    await requestRow.locator("[data-all-row]").click();
    await expect(noticeRow).toContainText("Taken back");
    await undoButton(noticeRow).click();
    await expect(undoButton(noticeRow)).toBeHidden();
    await expect(undoButton(requestRow)).toBeHidden();
    await expect(noticeRow).not.toContainText(/taken back/iu);
    await expect(requestRow).not.toContainText(/taken back/iu);
    await expect(requestRow).toContainText("Answered");
    await expect(noticeRow).toContainText("recorded your answer");
  });

  await test.step("undoing a relay notification in a second tab clears Taken back in the first", async () => {
    await inbox.open(org.slug, "waiting");
    const resolvedRow = await openResolved();
    await resolvedRow.locator("[data-queue-row]").click();
    await pane.getByRole("button", { name: "Not me", exact: true }).click();
    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
    const otherTab = await tab.context().newPage();
    try {
      await new InboxPage(otherTab, web).open(org.slug, "all");
      const noticeRow = otherTab
        .locator("li")
        .filter({ hasText: "recorded your answer" })
        .first();
      await undoButton(noticeRow).click();
      await expect(undoButton(noticeRow)).toBeHidden();
      await expect(resolvedRow).not.toContainText(/taken back/iu, {
        timeout: 15_000,
      });
      await expect(undoButton(resolvedRow)).toBeHidden();
      await expect(resolvedRow).toContainText("Ship it");
    } finally {
      await otherTab.close();
    }
  });
});
