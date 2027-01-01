import { expect, type Page, type Route } from "@playwright/test";

import { test } from "../fixtures";
import {
  approvalQuestion,
  setupApprovalOutcome,
} from "./approval-outcome-setup";
import { FocusedRequestPage } from "../pages/request";
import { setupHeldAnswerInbox } from "./held-answer-setup";

async function loseInboxReply(tab: Page, field: string, arrived: boolean) {
  let key: string | undefined;
  let execute: string | undefined;
  let sends = 0;
  let checks = 0;
  const intercept = async (route: Route) => {
    const request = route.request();
    const action = request.headers()["next-action"];
    const body = action && request.postData();
    if (body?.includes(field)) {
      key = Array.from(body.matchAll(/"([0-9a-f-]{36})"\]/gu)).at(-1)?.[1];
      const prepared = await route.fetch();
      execute = /"id":"([0-9a-f]+)","bound"/u.exec(await prepared.text())?.[1];
      return route.fulfill({ response: prepared });
    }
    if (execute && action === execute) {
      sends++;
      if (arrived) await route.fetch();
      return route.abort("connectionreset");
    }
    if (key && body?.includes(`"key":"${key}"`)) checks++;
    return route.fallback();
  };
  await tab.route("**/*", intercept);
  return {
    sends: () => sends,
    checks: () => checks,
    stop: () => tab.unroute("**/*", intercept),
  };
}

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
    questions: [
      "Should Scout tag the release?",
      "Should Scout publish release notes?",
    ],
  });
  if (!ctx) return;
  const { org, tab, space, web, asked, inbox } = ctx;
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

  await tab.unrouteAll({ behavior: "wait" });
  await inbox.open(org.slug);
  await inbox.select("Should Scout publish release notes?");
  await record.getByRole("button", { name: /Ship it/u }).click();
  const undo = record.getByRole("button", { name: "Undo", exact: true });
  const saveFailure = record.getByText(/Couldn’t save this change/u);

  for (const arrived of [false, true]) {
    const wire = await loseInboxReply(tab, '"undo":true', arrived);
    try {
      await undo.click();
      await expect.poll(wire.checks).toBe(1);
      if (arrived) {
        await expect(undo).toHaveCount(0);
        await expect(
          record.getByRole("button", { name: "Ship it" }),
        ).toBeEnabled();
      } else {
        await expect(
          record.getByText("Your decision didn’t arrive. Choose again."),
        ).toHaveCount(1);
        await expect(undo).toBeEnabled();
      }
      await expect(saveFailure).toHaveCount(0);
      expect(wire.sends()).toBe(1);
    } finally {
      await wire.stop();
    }
  }

  await inbox.open(org.slug);
  const question = record
    .getByText(/^Should Scout (?:tag the release|publish release notes)\?$/u)
    .first();
  const selectedQuestion = await question.innerText();
  const writeAnswer = record.getByRole("button", {
    name: /Write another answer/u,
  });
  const inboxAnswer = record.getByRole("textbox");
  await expect(writeAnswer.or(inboxAnswer)).toBeVisible();
  if (await writeAnswer.isVisible()) await writeAnswer.click();
  await inboxAnswer.fill(draft);
  const wire = await loseInboxReply(tab, `"text":"${draft}"`, true);
  try {
    await inbox.decide("Send");
    await expect.poll(wire.checks).toBe(1);
    await expect(
      record.getByText(selectedQuestion, { exact: true }).first(),
    ).toBeVisible();
    await expect(
      record.getByText(draft, { exact: true }).first(),
    ).toBeVisible();
    await expect(
      record.getByRole("button", { name: "Send", exact: true }),
    ).toHaveCount(0);
    expect(wire.sends()).toBe(1);
  } finally {
    await wire.stop();
  }
});

test("web/catch-up/inbox: keep the approval outcome after recovering its reply", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  if (!test.needs("surface.inbox")) return;
  const setup = await setupApprovalOutcome({
    target,
    discovery,
    page,
    signIn,
    connect,
  });
  if (!setup) return;
  const { org, tab, inbox } = setup;
  await inbox.open(org.slug);
  await inbox.select(approvalQuestion);

  const wire = await loseInboxReply(tab, '"operation":"approve_request"', true);
  try {
    await inbox.decide("Approve");
    await expect.poll(wire.checks).toBe(1);
    await expect(
      tab
        .getByRole("region", { name: "Selected record" })
        .getByRole("heading", {
          name: "You approved this",
        }),
    ).toBeVisible();
    expect(wire.sends()).toBe(1);
  } finally {
    await wire.stop();
  }
});
