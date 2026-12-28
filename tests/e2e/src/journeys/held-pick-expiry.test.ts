import { expect } from "@playwright/test";

import { test } from "../fixtures";
import { cliRecord, toolWrite } from "../flows";
import { setupHeldAnswerInbox } from "./held-answer-setup";

test("web/catch-up/inbox: held pick expiry handles beaten picks, earlier Undo, and settled Not me", async ({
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
      "Should Scout tag the release?",
      "Should Scout update the changelog?",
    ],
  });
  if (!ctx) return;
  const { org, session, space, tab, relay, asked, optionsOf, inbox, pane } =
    ctx;
  const [first, , third] = asked;
  if (!first || !third) throw new Error("Expected first and third questions");
  const thirdOpts = await optionsOf(third.key);
  await toolWrite(relay, "answer_request", {
    request_id: third.id,
    option: thirdOpts[0]?.id,
    quote: "Ship it.",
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

  await test.step("a settled Not me does not disable expiry for the next pick", async () => {
    await inbox.open(org.slug, "waiting");
    const toggle = tab.getByRole("button", { name: /^Resolved/u });
    if ((await toggle.getAttribute("aria-expanded")) !== "true")
      await toggle.click();
    await tab
      .locator("[data-queue-row]")
      .filter({ hasText: "Should Scout update the changelog?" })
      .first()
      .click();
    await pane.getByRole("button", { name: "Not me", exact: true }).click();
    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
    await expect
      .poll(
        async () =>
          cliRecord<{ status: string }>(
            await session.cli.run(
              "request",
              "show",
              third.key,
              "--space",
              space.slug,
            ),
          ).status,
        { timeout: 25_000 },
      )
      .toBe("pending");
    await inbox.open(org.slug, "waiting");
    await inbox.select("Should Scout update the changelog?");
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
});
