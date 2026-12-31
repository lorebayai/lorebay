import type { APIResponse, Request, Route } from "@playwright/test";

import { expect, test } from "../fixtures";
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
import { Shell } from "../pages/shell";
import { SignInPage } from "../pages/sign-in";
import { loginOf } from "../target";

interface RequestRecord {
  readonly status: string;
  readonly hold?: {
    readonly state: string;
    readonly deadline: string;
    readonly server_time: string;
  };
}

test("web/catch-up/inbox: Undo a held answer while offline", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
  openContext,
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
  const space = await spaceWith(session, `Refunds ${person.username}`);
  const agent = await connect(org, person, "Scout");
  await joinSpace(session, agent, space, "Scout");
  const spaces = toolRecord<{
    items: readonly { caller_person_id: string }[];
  }>(await agent.call("list_spaces", {}));
  const question = "Should Scout refund the late order?";
  const ask = async (text: string) =>
    toolRecord<{ key: string }>(
      await toolWrite(agent, "ask_question", {
        space_id: space.id,
        to: spaces.items[0]?.caller_person_id,
        question: text,
        options: [
          { label: "Refund the order", recommended: true },
          { label: "Keep the charge" },
        ],
        wait: false,
      }),
    );
  const { key } = await ask(question);
  const onServer = async () =>
    cliRecord<RequestRecord>(
      await session.cli.run("request", "show", key, "--space", space.slug),
    );
  const inbox = new InboxPage(tab, web);
  const pane = tab.getByLabel("Selected record");
  const option = pane.getByRole("button", { name: /Refund the order/u });
  const undo = pane.getByRole("button", { name: "Undo", exact: true });
  const waiting = pane.getByText("Your decision didn’t arrive. Choose again.");

  await test.step("a refused written answer can be sent after signing back in", async () => {
    const writtenQuestion = "When should Scout refund the damaged order?";
    await ask(writtenQuestion);
    await inbox.open(org.slug);
    await inbox.select(writtenQuestion);
    const otherBrowser = await openContext(await tab.context().storageState());
    const otherTab = await otherBrowser.newPage();
    await new InboxPage(otherTab, web).open(org.slug);
    const inboxPath = new URL(tab.url()).pathname;
    const onInbox = (url: URL) => url.pathname === inboxPath;
    let revoked = false;
    await tab.route(onInbox, async (route) => {
      if (!revoked && route.request().headers()["next-action"]) {
        revoked = true;
        await new Shell(otherTab, web).signOut();
      }
      await route.continue();
    });
    const words = "Refund the order after confirming the delivery date.";
    const answer = pane.getByRole("textbox");
    const send = pane.getByRole("button", { name: "Send", exact: true });
    await pane.getByRole("button", { name: /Write another answer/u }).click();
    await answer.fill(words);
    const refused = tab.waitForResponse(
      (response) =>
        response.status() === 401 &&
        Boolean(response.request().headers()["next-action"]),
    );
    await send.click();
    await refused;
    const signInLink = tab.getByRole("link", { name: "Sign in to send." });
    const [signInTab] = await Promise.all([
      tab.context().waitForEvent("page"),
      signInLink.click(),
    ]);
    await new SignInPage(signInTab, web).submit(
      loginOf(person),
      person.password,
    );
    await expect(signInTab).not.toHaveURL(/\/sign-in(?:\?|$)/u);
    await tab.unroute(onInbox);
    await tab.bringToFront();
    await expect(answer).toHaveValue(words);
    await send.click();
    await expect(pane.getByRole("status")).toContainText(words);
  });

  await inbox.select(question);

  await test.step("an older Inbox page leaves Undo available offline", async () => {
    const refreshQuestion = "Should Scout waive the return fee?";
    const refreshRow = tab
      .locator("[data-queue-row]")
      .filter({ hasText: refreshQuestion });
    const inboxPath = new URL(tab.url()).pathname;
    const onInbox = (url: URL) => url.pathname === inboxPath;
    const ready = Promise.withResolvers<{
      route: Route;
      response: APIResponse;
    }>();
    const pending = new Set<Request>();
    const finished = (request: Request) => pending.delete(request);
    const held: { captured: boolean; route?: Route; offline: boolean } = {
      captured: false,
      offline: false,
    };
    const blockPageRead = () => held.offline || held.captured;
    const gate = async (route: Route) => {
      const request = route.request();
      const headers = request.headers();
      const pageRead = request.method() === "GET" && "rsc" in headers;
      // A list action could reveal the marker before the delayed page lands.
      const listRead =
        request.method() === "POST" &&
        "next-action" in headers &&
        request.postData()?.includes('"order":');
      if (held.offline || (held.captured && pageRead) || listRead) {
        await route.abort("internetdisconnected");
      } else if (pageRead && !("next-router-prefetch" in headers)) {
        const response = await route.fetch();
        const body = response.ok() ? await response.text() : "";
        if (blockPageRead()) await route.abort("internetdisconnected");
        else if (body.includes(refreshQuestion)) {
          held.captured = true;
          held.route = route;
          ready.resolve({ route, response });
        } else await route.fulfill({ response });
      } else {
        pending.add(request);
        await route.continue();
      }
    };
    await expect(option).toBeEnabled();
    tab.on("requestfinished", finished);
    tab.on("requestfailed", finished);
    await tab.route(onInbox, gate);
    try {
      await ask(refreshQuestion);
      await tab.context().setOffline(true);
      await tab.context().setOffline(false);
      const older = await ready.promise;
      await option.click();
      await expect(undo).toBeVisible();
      held.offline = true;
      await tab.context().setOffline(true);
      await expect.poll(() => pending.size).toBe(0);
      await expect(refreshRow).toBeHidden();
      held.route = undefined;
      await older.route.fulfill({ response: older.response });
      await expect(refreshRow).toBeVisible();
      await expect(undo).toBeVisible();
      await expect(option).toBeHidden();
      await undo.click();
      await expect(waiting).toBeVisible();
      await expect(option).toBeHidden();
    } finally {
      await held.route?.abort("internetdisconnected");
      await tab.unroute(onInbox, gate);
      tab.off("requestfinished", finished);
      tab.off("requestfailed", finished);
      await tab.context().setOffline(false);
    }
    await expect(undo).toBeVisible();
    expect(await onServer()).toMatchObject({
      status: "pending",
      hold: { state: "held" },
    });
    await undo.click();
    await expect(option).toBeEnabled();
    await expect(waiting).toBeHidden();
    expect(await onServer()).toMatchObject({
      status: "pending",
      hold: { state: "taken_back" },
    });
  });

  await test.step("an Undo that misses the hold leaves the answer", async () => {
    await option.click();
    await expect(undo).toBeVisible();
    const { hold } = await onServer();
    if (!hold) throw new Error("The server holds no answer");
    const left = Date.parse(hold.deadline) - Date.parse(hold.server_time);
    await tab.context().setOffline(true);
    await undo.click();
    await expect(waiting).toBeVisible();
    await expect(pane.getByText("Refund the order").first()).toBeVisible();
    await expect(option).toBeHidden();
    await expect(undo).toBeHidden({ timeout: left + 10_000 });
    await tab.context().setOffline(false);
    await expect
      .poll(async () => (await onServer()).status, { timeout: left + 10_000 })
      .not.toBe("pending");
    await expect(option).toBeHidden();
    await expect(undo).toBeHidden();
  });
});
