import { expect } from "@playwright/test";

import { test } from "../fixtures";
import { setupHeldAnswerInbox } from "./held-answer-setup";

test("web/catch-up/inbox: a lost decision reply asks by key and shows the receipt", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const title = "Should Scout tag the release?";
  const ctx = await setupHeldAnswerInbox({
    target,
    discovery,
    page,
    signIn,
    connect,
    needsInbox: () => test.needs("surface.inbox"),
    questions: [title],
  });
  if (!ctx) return;
  const { org, tab, inbox, pane } = ctx;
  await inbox.open(org.slug, "waiting");
  await inbox.select(title);
  const ask = Promise.withResolvers<undefined>();
  const release = Promise.withResolvers<undefined>();
  let deliveryAction: string | undefined;
  let key: string | undefined;
  let sends = 0;
  await tab.route("**/*", async (route) => {
    const request = route.request();
    const action = request.headers()["next-action"];
    const body = request.postData();
    if (
      action &&
      body?.includes('"operation":"answer_request"') &&
      !deliveryAction
    ) {
      const prepared = await route.fetch();
      const flight = await prepared.text();
      // The closure's bound arguments are opaque to the browser.
      const reference = /"execute":"\$h([0-9a-f]+)"/u.exec(flight)?.[1];
      deliveryAction = reference
        ? flight
            .split("\n")
            .find((line) => line.startsWith(`${reference}:`))
            ?.match(/"id":"([^"]+)"/u)?.[1]
        : undefined;
      key = /,"([0-9a-f-]+)"\]$/u.exec(body)?.[1];
      await route.fulfill({ response: prepared });
      return;
    }
    if (action && action === deliveryAction) {
      sends++;
      if (sends === 1) {
        await route.fetch();
        await route.abort("connectionreset");
        return;
      }
    }
    if (key && action && body?.includes(`"key":"${key}"`)) {
      ask.resolve(undefined);
      await release.promise;
    }
    await route.fallback();
  });
  const pick = pane.getByRole("button", { name: /Ship it/u });
  await pick.click();
  try {
    await expect(
      pane.getByText(/Checking whether your decision reached/u),
    ).toBeVisible();
    await expect(pane.getByRole("button", { name: /Hold it/u })).toBeDisabled();
  } finally {
    release.resolve(undefined);
  }
  await ask.promise;
  await expect(
    pane.getByRole("button", { name: "Undo", exact: true }),
  ).toBeVisible();
  await expect(pane.getByRole("button", { name: "Try again" })).toHaveCount(0);
  expect(sends).toBe(1);
});
