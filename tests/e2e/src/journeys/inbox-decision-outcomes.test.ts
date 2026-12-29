import { at } from "../address";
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

interface RequestRecord {
  readonly status: string;
  readonly hold?: {
    readonly state: string;
  };
}

test("web/catch-up/inbox: failed decisions never retry and confirmed lost replies show no failure", async ({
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

  const space = await spaceWith(session, `Orders ${person.username}`);
  const agent = await connect(org, person, "Scout");
  await joinSpace(session, agent, space, "Scout");
  const spaces = toolRecord<{
    items: readonly { caller_person_id: string }[];
  }>(await agent.call("list_spaces", {}));
  const to = spaces.items[0]?.caller_person_id;

  const task = toolRecord<{ task_id: string }>(
    await toolWrite(agent, "start_task", {
      space_id: space.id,
      title: "Close out late refund",
    }),
  );
  const questionA = "Should Scout archive the late refund note?";
  const askA = toolRecord<{ id: string; key: string }>(
    await toolWrite(agent, "ask_question", {
      space_id: space.id,
      task_id: task.task_id,
      to,
      question: questionA,
      options: [
        { label: "Archive the note", recommended: true },
        { label: "Keep it open" },
      ],
      wait: false,
    }),
  );
  toolRecord(
    await toolWrite(agent, "finish_task", {
      task_id: task.task_id,
      state: "done",
      result: {
        headline: "Finished refund review.",
        next: "Review the archived note.",
      },
    }),
  );

  const questionB = "Should Scout send the replacement email?";
  const askB = toolRecord<{ id: string; key: string }>(
    await toolWrite(agent, "ask_question", {
      space_id: space.id,
      to,
      question: questionB,
      options: [
        { label: "Send email now", recommended: true },
        { label: "Wait until morning" },
      ],
      wait: false,
    }),
  );

  const onServer = async (key: string) =>
    cliRecord<RequestRecord>(
      await session.cli.run("request", "show", key, "--space", space.slug),
    );

  const inboxPath = new URL(at(web, "inbox").href).pathname;
  const onInbox = (url: URL) => url.pathname === inboxPath;
  const pane = tab.getByLabel("Selected record");
  const inbox = new InboxPage(tab, web);

  await test.step("failed Dismiss offers no retry and cannot overwrite a newer answer", async () => {
    const linked = at(web, "inbox");
    linked.searchParams.set("namespace", org.slug);
    linked.searchParams.set("request", askA.id);
    await tab.goto(linked.href);
    await expect(
      pane.getByRole("heading", { level: 2, name: questionA }),
    ).toBeVisible();

    let dismissedBlocked = false;
    await tab.route(onInbox, async (route) => {
      const body = route.request().postData() ?? "";
      if (
        !dismissedBlocked &&
        route.request().headers()["next-action"] &&
        body.includes("decline_request")
      ) {
        dismissedBlocked = true;
        await route.fulfill({
          status: 503,
          contentType: "text/plain",
          body: "Service Unavailable",
        });
        return;
      }
      await route.continue();
    });

    await pane
      .getByRole("button", { name: /^More (?:request )?actions$/ })
      .click();
    await tab.getByRole("menuitem", { name: "Dismiss", exact: true }).click();
    await expect.poll(() => dismissedBlocked).toBe(true);
    await tab.unroute(onInbox);
    expect(await onServer(askA.key)).toMatchObject({ status: "pending" });

    await inbox.select(questionB);
    await expect(
      pane.getByRole("heading", { level: 2, name: questionB }),
    ).toBeVisible();
    await expect(
      tab.getByRole("button", { name: "Try again", exact: true }),
    ).toHaveCount(0);

    const otherBrowser = await openContext(await tab.context().storageState());
    const otherTab = await otherBrowser.newPage();
    const otherInbox = new InboxPage(otherTab, web);
    await otherInbox.open(org.slug);
    await otherInbox.select(questionA);
    await otherTab
      .getByLabel("Selected record")
      .getByRole("button", { name: /Archive the note/i })
      .click();
    await expect(
      otherTab.getByLabel("Selected record").getByRole("button", {
        name: "Undo",
        exact: true,
      }),
    ).toBeVisible();
    await otherBrowser.close();

    expect(await onServer(askA.key)).toMatchObject({
      status: "pending",
      hold: { state: "held" },
    });
    await expect(
      tab.getByRole("button", { name: "Try again", exact: true }),
    ).toHaveCount(0);
  });

  await test.step("dropped reply after server accepts hold shows You answered with no error", async () => {
    await inbox.open(org.slug);
    await inbox.select(questionB);
    await expect(
      pane.getByRole("heading", { level: 2, name: questionB }),
    ).toBeVisible();

    let dropped = false;
    await tab.route(onInbox, async (route) => {
      if (!dropped && route.request().headers()["next-action"]) {
        const response = await route.fetch();
        const serverState = await onServer(askB.key);
        if (serverState.hold?.state === "held") {
          dropped = true;
          await route.abort("failed");
          return;
        }
        await route.fulfill({ response });
        return;
      }
      await route.continue();
    });

    await pane.getByRole("button", { name: /Send email now/i }).click();
    await expect.poll(() => dropped).toBe(true);
    await tab.unroute(onInbox);

    await expect(
      pane.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible({ timeout: 30_000 });
    await expect(
      pane.getByText("That didn’t go through. Choose again."),
    ).toHaveCount(0);
    await expect(
      tab.getByRole("button", { name: "Try again", exact: true }),
    ).toHaveCount(0);
    expect(await onServer(askB.key)).toMatchObject({
      status: "pending",
      hold: { state: "held" },
    });
  });

  await test.step("write dropped before reaching server prompts Choose again with no retry", async () => {
    const questionC = "Should Scout include the return label?";
    const askC = toolRecord<{ key: string }>(
      await toolWrite(agent, "ask_question", {
        space_id: space.id,
        to,
        question: questionC,
        options: [
          { label: "Include the label", recommended: true },
          { label: "Send instructions only" },
        ],
        wait: false,
      }),
    );

    await inbox.open(org.slug);
    await inbox.select(questionC);
    await expect(
      pane.getByRole("heading", { level: 2, name: questionC }),
    ).toBeVisible();

    let dropped = false;
    await tab.route(onInbox, async (route) => {
      const body = route.request().postData() ?? "";
      if (
        !dropped &&
        route.request().headers()["next-action"] &&
        body.includes("answer_request")
      ) {
        dropped = true;
        await route.abort("failed");
        return;
      }
      await route.continue();
    });

    await pane.getByRole("button", { name: /Include the label/i }).click();
    await expect.poll(() => dropped).toBe(true);
    await tab.unroute(onInbox);

    await expect(
      pane.getByText("That didn’t go through. Choose again."),
    ).toBeVisible({ timeout: 30_000 });
    await expect(
      pane.getByRole("button", { name: /Include the label/i }),
    ).toBeEnabled();
    await expect(
      tab.getByRole("button", { name: "Try again", exact: true }),
    ).toHaveCount(0);
    expect(await onServer(askC.key)).toMatchObject({ status: "pending" });
  });
});
