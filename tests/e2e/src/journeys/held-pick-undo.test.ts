import { expect } from "@playwright/test";

import { test } from "../fixtures";
import { setupHeldAnswerInbox } from "./held-answer-setup";

test("web/catch-up/inbox: a second pick right after an Undo keeps its Undo", async ({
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
    questions: ["Should Scout tag the release?"],
  });
  if (!ctx) return;
  const { org, tab, inbox, pane } = ctx;
  const undo = pane.getByRole("button", { name: "Undo", exact: true });
  const holdIt = pane.getByRole("button", { name: /Hold it/u });
  await inbox.open(org.slug, "waiting");
  await inbox.select("Should Scout tag the release?");
  await pane.getByRole("button", { name: /Ship it/u }).click();
  await expect(undo).toBeVisible();

  // Holds the record read that follows the Undo's list read,
  // so the second pick meets it unfinished.
  const read = Promise.withResolvers<undefined>();
  const answer = Promise.withResolvers<undefined>();
  let undone = false;
  let listed = false;
  await tab.route("**/*", async (route) => {
    const body = route.request().postData();
    if (body?.includes('"undo":true')) undone = true;
    else if (undone && body?.includes('"tab":')) listed = true;
    else if (listed && body?.includes('"request":{')) {
      read.resolve(undefined);
      await answer.promise;
    }
    await route.fallback();
  });
  await undo.click();
  await read.promise;
  await expect(holdIt).toBeEnabled();
  answer.resolve(undefined);
  await holdIt.click();
  await expect(undo).toBeVisible();
});
