import { expect, type Locator } from "@playwright/test";

import { test } from "../fixtures";
import {
  agentNeeds,
  cliRecord,
  expectInboxUnreleased,
  joinSpace,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
} from "../flows";
import { InboxPage } from "../pages/inbox";

const undoButton = (row: Locator) =>
  row.getByRole("button", { name: /^Undo\b/u });

test("web/catch-up/inbox: held rows stay held across reload and selection changes, and beaten picks yield", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(1);
  const gates = [...signInNeeds, "surface.web_api", ...agentNeeds] as const;
  if (!(await needsWithRefusals({ discovery, page, org }, ...gates))) return;
  const web = org.web ?? discovery.bases.web;
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const tab = session.page;
  if (!test.needs("surface.inbox")) {
    await expectInboxUnreleased(tab, web, org.slug);
    return;
  }
  const space = await spaceWith(session, `Releases ${person.username}`);
  const scout = await connect(org, person, "Scout");
  const relay = await connect(org, person, "Relay");
  await joinSpace(session, scout, space, "Scout");
  await joinSpace(session, relay, space, "Relay");
  const me = toolRecord<{ items: readonly { caller_person_id: string }[] }>(
    await scout.call("list_spaces", {}),
  ).items[0]?.caller_person_id;
  const ask = async (question: string) =>
    toolRecord<{ id: string; key: string }>(
      await toolWrite(scout, "ask_question", {
        space_id: space.id,
        to: me,
        question,
        options: [
          { label: "Ship it", recommended: true },
          { label: "Hold it" },
        ],
        wait: false,
      }),
    );
  const optionsOf = async (key: string) =>
    cliRecord<{ words: { options: readonly { id: string; label: string }[] } }>(
      await session.cli.run("request", "show", key, "--space", space.slug),
    ).words.options;
  const first = await ask("Should Scout ship the release?");
  const second = await ask("Should Scout update the changelog?");
  await ask("Should Scout tag the release?");
  const secondOpts = await optionsOf(second.key);
  await toolWrite(relay, "answer_request", {
    request_id: second.id,
    option: secondOpts[0]?.id,
    quote: "Ship it.",
  });

  const inbox = new InboxPage(tab, web);
  const pane = tab.getByLabel("Selected record");

  await test.step("switching selection keeps a newly accepted Not me hold and Undo", async () => {
    await inbox.open(org.slug, "waiting");
    const resolvedToggle = tab.getByRole("button", { name: /^Resolved/u });
    if ((await resolvedToggle.getAttribute("aria-expanded")) !== "true")
      await resolvedToggle.click();
    const resolvedRow = tab
      .locator("[data-queue-row]")
      .filter({ hasText: "Should Scout update the changelog?" })
      .first()
      .locator("..");
    await resolvedRow.locator("[data-queue-row]").click();
    await pane.getByRole("button", { name: "Not me", exact: true }).click();
    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
    // Immediately select the other row before the list refresh completes.
    await inbox.select("Should Scout ship the release?");
    await expect(resolvedRow).toContainText("Taken back");
    await expect(undoButton(resolvedRow)).toBeVisible();
    await undoButton(resolvedRow).click();
    await expect(undoButton(resolvedRow)).toBeHidden();
    await expect(resolvedRow).toContainText("Ship it");
  });

  await test.step("a reloaded relay notification in All keeps Taken back and Undo, and undoing it clears the request row too", async () => {
    await inbox.open(org.slug, "waiting");
    const resolvedToggle = tab.getByRole("button", { name: /^Resolved/u });
    if ((await resolvedToggle.getAttribute("aria-expanded")) !== "true")
      await resolvedToggle.click();
    await tab
      .locator("[data-queue-row]")
      .filter({ hasText: "Should Scout update the changelog?" })
      .first()
      .click();
    await pane.getByRole("button", { name: "Not me", exact: true }).click();
    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
    await tab.getByRole("tab", { name: "All", exact: true }).click();
    const noticeRow = tab
      .locator("li")
      .filter({ hasText: "recorded your answer" })
      .first();
    const requestRow = tab
      .locator("li")
      .filter({ hasText: "Should Scout update the changelog?" })
      .first();
    // Ensure a different row is selected so the notice row stays unselected.
    await requestRow.locator("[data-all-row]").click();
    await expect(noticeRow).toContainText("Taken back");
    await expect(undoButton(noticeRow)).toBeVisible();
    await undoButton(noticeRow).click();
    await expect(undoButton(noticeRow)).toBeHidden();
    await expect(undoButton(requestRow)).toBeHidden();
    await expect(noticeRow).not.toContainText(/taken back/iu);
    await expect(requestRow).not.toContainText(/taken back/iu);
    await expect(requestRow).toContainText("Ship it");
  });

  await test.step("a reloaded relay notification in All keeps Taken back and Undo", async () => {
    await inbox.open(org.slug, "all");
    const noticeRow = tab
      .locator("li")
      .filter({ hasText: "recorded your answer" })
      .first();
    await noticeRow.locator("[data-all-row]").click();
    await pane.getByRole("button", { name: "Not me", exact: true }).click();
    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
    await inbox.open(org.slug, "all");
    const requestRow = tab
      .locator("li")
      .filter({ hasText: "Should Scout update the changelog?" })
      .first();
    // Ensure a different row is selected in All so the notice row is unselected.
    await requestRow.locator("[data-all-row]").click();
    await expect(noticeRow).toContainText("Taken back");
    await expect(undoButton(noticeRow)).toBeVisible();
    await undoButton(noticeRow).click();
    await expect(undoButton(noticeRow)).toBeHidden();
    await expect(undoButton(requestRow)).toBeHidden();
    await expect(noticeRow).not.toContainText(/taken back/iu);
    await expect(requestRow).not.toContainText(/taken back/iu);
    await expect(requestRow).toContainText("Ship it");
    await expect(noticeRow).toContainText("recorded your answer");
  });

  await test.step("an earlier Undo does not disable expiry for the next pick", async () => {
    await tab.clock.install();
    await inbox.open(org.slug, "waiting");
    await inbox.select("Should Scout tag the release?");
    await pane.getByRole("button", { name: /Ship it/u }).click();
    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
    await pane.getByRole("button", { name: "Undo", exact: true }).click();
    await expect(pane.getByRole("button", { name: /Hold it/u })).toBeVisible();
    await pane.getByRole("button", { name: /Hold it/u }).click();
    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
    await tab.context().setOffline(true);
    await tab.clock.fastForward(15_000);
    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toBeHidden();
    await expect(pane).toContainText("Hold it");
    await tab.context().setOffline(false);
  });

  await test.step("a beaten pick does not replace the winning relay answer while offline", async () => {
    await inbox.open(org.slug, "waiting");
    await inbox.select("Should Scout ship the release?");
    await pane.getByRole("button", { name: /Ship it/u }).click();
    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
    const firstOpts = await optionsOf(first.key);
    await toolWrite(relay, "answer_request", {
      request_id: first.id,
      option: firstOpts[1]?.id,
      quote: "Hold it.",
    });
    await tab.getByRole("tab", { name: "All", exact: true }).click();
    const pickRow = tab
      .locator("li")
      .filter({ hasText: "Should Scout ship the release?" })
      .first();
    await expect(pickRow).toContainText("Hold it");
    await tab.context().setOffline(true);
    await tab.clock.fastForward(15_000);
    await expect(pickRow).toContainText("Hold it");
    await expect(pickRow).not.toContainText("Ship it");
    await tab.context().setOffline(false);
  });
});
