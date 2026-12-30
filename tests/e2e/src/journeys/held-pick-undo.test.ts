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
  const undoBodies: string[] = [];
  let listed = false;
  await tab.route("**/*", async (route) => {
    const body = route.request().postData();
    if (body?.includes('"undo":true')) {
      undoBodies.push(body);
    } else if (undoBodies.length > 0 && body?.includes('"tab":')) {
      listed = true;
    } else if (
      listed &&
      body?.includes('"request":{') &&
      !body.includes('"kind":')
    ) {
      read.resolve(undefined);
      await answer.promise;
    }
    await route.fallback();
  });
  const uuid7 =
    /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u;
  const heldOf = (body: string | undefined) => {
    const match = /"held":"([^"]+)"/u.exec(body ?? "");
    return match?.[1];
  };
  await undo.click();
  await read.promise;
  const firstHeld = heldOf(undoBodies[0]);
  expect(firstHeld).toMatch(uuid7);
  await expect(holdIt).toBeEnabled();
  await holdIt.click();
  answer.resolve(undefined);
  await expect(undo).toBeVisible();
  await undo.click();
  await expect.poll(() => undoBodies.length).toBe(2);
  const secondHeld = heldOf(undoBodies[1]);
  expect(secondHeld).toMatch(uuid7);
  expect(secondHeld).not.toBe(firstHeld);
  await expect(holdIt).toBeEnabled();
});
