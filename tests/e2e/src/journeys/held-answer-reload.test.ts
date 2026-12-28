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

test("web/catch-up/inbox: held rows show as held with Undo after reload", async ({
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
  const spaces = toolRecord<{ items: readonly { caller_person_id: string }[] }>(
    await scout.call("list_spaces", {}),
  );
  const me = spaces.items[0]?.caller_person_id;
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
  await ask("Should Scout ship the release?");
  const second = await ask("Should Scout update the changelog?");
  const shownSecond = cliRecord<{
    words: { options: readonly { id: string }[] };
  }>(
    await session.cli.run("request", "show", second.key, "--space", space.slug),
  );
  await toolWrite(relay, "answer_request", {
    request_id: second.id,
    option: shownSecond.words.options[0]?.id,
    quote: "Ship it.",
  });

  const inbox = new InboxPage(tab, web);
  const pane = tab.getByLabel("Selected record");
  const undoButton = (row: Locator) =>
    row.getByRole("button", { name: /^Undo\b/u });

  await test.step("a held pick shows as answered with Undo in All after reload", async () => {
    await inbox.open(org.slug);
    await inbox.select("Should Scout ship the release?");
    await pane.getByRole("button", { name: /Ship it/u }).click();
    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
    await inbox.open(org.slug, "all");
    const pickRow = tab
      .locator("li")
      .filter({ hasText: "Should Scout ship the release?" })
      .first();
    await expect(pickRow).toContainText("Ship it");
    await expect(undoButton(pickRow)).toBeVisible();
  });

  await test.step("a held Not me shows as Taken back with Undo without selecting it", async () => {
    await inbox.open(org.slug, "all");
    await inbox.select("Should Scout update the changelog?");
    await pane.getByRole("button", { name: "Not me", exact: true }).click();
    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
    await inbox.open(org.slug, "waiting");
    const resolvedToggle = tab.getByRole("button", { name: /^Resolved/u });
    if (await resolvedToggle.isVisible()) {
      const expanded = await resolvedToggle.getAttribute("aria-expanded");
      if (expanded !== "true") await resolvedToggle.click();
    }
    const waitingNotMeRow = tab
      .locator("[data-queue-row]")
      .filter({ hasText: "Should Scout update the changelog?" })
      .first()
      .locator("..");
    await expect(waitingNotMeRow).toContainText("Taken back");
    await expect(undoButton(waitingNotMeRow)).toBeVisible();
    await undoButton(waitingNotMeRow).click();
    await expect(undoButton(waitingNotMeRow)).toBeHidden();
  });

  await test.step("a held Not me shows as Taken back with Undo in All after reload", async () => {
    await inbox.open(org.slug, "all");
    await inbox.select("Should Scout update the changelog?");
    await pane.getByRole("button", { name: "Not me", exact: true }).click();
    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
    await inbox.open(org.slug, "all");
    const allNotMeRow = tab
      .locator("li")
      .filter({ hasText: "Should Scout update the changelog?" })
      .first();
    await expect(allNotMeRow).toContainText("Taken back");
    await expect(undoButton(allNotMeRow)).toBeVisible();
    await undoButton(allNotMeRow).click();
    await expect(undoButton(allNotMeRow)).toBeHidden();
  });
});
