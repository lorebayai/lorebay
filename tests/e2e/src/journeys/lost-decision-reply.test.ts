import { expect } from "@playwright/test";

import { test } from "../fixtures";
import { FocusedRequestPage } from "../pages/request";
import { setupHeldAnswerInbox } from "./held-answer-setup";

test("web/requests: a lost decision reply asks by key and shows the receipt", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  if (!test.needs("surface.focused_view") || !test.needs("surface.space_pages"))
    return;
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
  const { org, tab, space, web, asked } = ctx;
  const request = asked[0];
  if (!request) throw new Error("The request was not created");
  await new FocusedRequestPage(tab, web).openSpaceRequest(
    org.slug,
    space.slug,
    request.key,
  );
  const record = tab.getByRole("region", { name: "Selected record" });

  const release = Promise.withResolvers<undefined>();
  let key: string | undefined;
  let sends = 0;
  let outcomeChecks = 0;
  await tab.route("**/*", async (route) => {
    const request = route.request();
    const body = request.headers()["next-action"] && request.postData();
    if (body && body.includes('"option":')) {
      sends++;
      if (sends === 1) {
        key = /"idempotencyKey":"([^"]+)"/u.exec(body)?.[1];
        await route.fetch();
        await route.abort("connectionreset");
        return;
      }
    }
    if (key && body && body.includes(`"key":"${key}"`)) {
      outcomeChecks++;
      if (outcomeChecks === 1) {
        await route.abort("connectionreset");
        return;
      }
      await release.promise;
    }
    await route.fallback();
  });
  await record.getByRole("button", { name: /Ship it/u }).click();
  try {
    await expect(
      record.getByText(/Checking whether your decision reached/u),
    ).toBeVisible();
    await expect(
      record.getByRole("button", { name: /Hold it/u }),
    ).toBeDisabled();
    await expect.poll(() => outcomeChecks).toBe(2);
    expect(await tab.evaluate(() => navigator.onLine)).toBe(true);
  } finally {
    release.resolve(undefined);
  }
  await expect(
    record.getByRole("button", { name: "Undo", exact: true }),
  ).toBeVisible();
  await expect(
    record.getByText("Your decision was recorded.", { exact: true }),
  ).toHaveCount(0);
  await expect(record.getByRole("button", { name: "Try again" })).toHaveCount(
    0,
  );
  expect(sends).toBe(1);
  expect(outcomeChecks).toBe(2);

  await tab.unrouteAll({ behavior: "wait" });
  let undoKey: string | undefined;
  let undoWrites = 0;
  let undoChecks = 0;
  await tab.route("**/*", async (route) => {
    const request = route.request();
    const body = request.headers()["next-action"] && request.postData();
    if (body?.includes('"undo":true')) {
      undoWrites++;
      if (undoWrites === 1) {
        undoKey = /"idempotencyKey":"([^"]+)"/u.exec(body)?.[1];
        await route.fetch();
        await route.abort("connectionreset");
        return;
      }
    }
    if (undoKey && body?.includes(`"key":"${undoKey}"`)) undoChecks++;
    await route.fallback();
  });
  await record.getByRole("button", { name: "Undo", exact: true }).click();
  await expect.poll(() => undoChecks).toBe(1);
  await record.getByRole("button", { name: /Write another answer/u }).click();
  await expect(
    record.getByText("Your decision was recorded.", { exact: true }),
  ).toHaveCount(0);
  const draft = "Tag the release after the smoke test passes.";
  const answer = record.getByRole("textbox");
  await answer.fill(draft);
  await expect(answer).toHaveValue(draft);
  await expect(
    record.getByRole("button", { name: "Send", exact: true }),
  ).toBeEnabled();
  expect(undoWrites).toBe(1);
});
