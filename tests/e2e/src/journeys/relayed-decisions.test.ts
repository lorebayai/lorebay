import { expect } from "@playwright/test";

import { test } from "../fixtures";
import { cliItems, toolWrite } from "../flows";
import { setupHeldAnswerInbox, undoButton } from "./held-answer-setup";

test("web/catch-up/inbox: Recorded by agents filter, agent links, reload, and Not me", async ({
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
    questions: ["Should Scout publish the changelog today?"],
  });
  if (!ctx) return;
  const { org, web, session, tab, relay, asked, optionsOf, inbox, pane } = ctx;
  const question = asked[0];
  if (!question) throw new Error("Expected question");
  const options = await optionsOf(question.key);
  const relayInfo = cliItems<{ id: string; name: string }>(
    await session.cli.run("agent", "list"),
  ).find((entry) => entry.name === "Relay");
  if (!relayInfo) throw new Error("Expected Relay agent");
  await toolWrite(relay, "answer_request", {
    request_id: question.id,
    option: options[0]?.id,
    quote: "Publish it after QA signs off.",
  });

  await test.step("Recorded by agents shows the relayed decision and keeps filter on reload", async () => {
    await inbox.open(org.slug, "waiting");
    const chip = tab.getByRole("button", {
      name: "Recorded by agents",
      exact: true,
    });
    await expect(chip).toBeVisible();
    await chip.click();
    await expect(chip).toHaveAttribute("aria-pressed", "true");
    await expect(tab).toHaveURL(/view=relayed/u);
    const row = tab
      .locator("[data-queue-row]")
      .filter({ hasText: "Publish it after QA signs off." })
      .first();
    await expect(row).toBeVisible();
    await tab.reload();
    await expect(
      tab.getByRole("button", { name: "Recorded by agents", exact: true }),
    ).toHaveAttribute("aria-pressed", "true");
    await expect(row).toBeVisible();
  });

  await test.step("Not me hold and Undo work on a relayed decision", async () => {
    const row = tab
      .locator("[data-queue-row]")
      .filter({ hasText: "Publish it after QA signs off." })
      .first();
    const rowGroup = row.locator("..");
    await row.click();
    await pane.getByRole("button", { name: "Not me", exact: true }).click();
    await expect(undoButton(rowGroup)).toBeVisible();
    await undoButton(rowGroup).click();
    await expect(undoButton(rowGroup)).toBeHidden();
    await expect(row).toContainText("Publish it after QA signs off.");
  });

  await test.step("Agent view and Disconnect dialog link to the relayed view by agent ID", async () => {
    const agentUrl = new URL(`/agents/${encodeURIComponent("Relay")}`, web);
    agentUrl.searchParams.set("namespace", org.slug);
    await tab.goto(agentUrl.href);
    const link = tab.getByRole("link", {
      name: "Recorded by Relay",
      exact: true,
    });
    await expect(link).toBeVisible();
    await expect(link).toHaveAttribute(
      "href",
      new RegExp(`view=relayed.*agent=${relayInfo.id}`, "u"),
    );
    const disconnectButton = tab.getByRole("button", {
      name: "Disconnect",
      exact: true,
    });
    if (await disconnectButton.isVisible()) {
      await disconnectButton.click();
      const dialogLink = tab.getByRole("link", {
        name: "See what Relay recorded in your name",
        exact: true,
      });
      await expect(dialogLink).toBeVisible();
      await expect(dialogLink).toHaveAttribute(
        "href",
        new RegExp(`view=relayed.*agent=${relayInfo.id}`, "u"),
      );
      await dialogLink.click();
      await expect(tab).toHaveURL(
        new RegExp(`view=relayed.*agent=${relayInfo.id}`, "u"),
      );
    } else {
      await link.click();
      await expect(tab).toHaveURL(
        new RegExp(`view=relayed.*agent=${relayInfo.id}`, "u"),
      );
    }
    await expect(
      tab.getByRole("button", { name: "Recorded by agents", exact: true }),
    ).toHaveAttribute("aria-pressed", "true");
    await tab.goBack();
    await expect(tab).toHaveURL(/\/agents\//u);
  });

  await test.step("Empty relayed view shows the org empty state", async () => {
    await inbox.open(
      org.slug,
      "relayed",
      "01948b10-0000-7000-8000-000000000099",
    );
    await expect(
      tab.getByText(
        new RegExp(`Nothing was recorded in your name in.*${org.name}`, "u"),
      ),
    ).toBeVisible();
  });
});
