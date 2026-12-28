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
  const { key } = toolRecord<{ key: string }>(
    await toolWrite(agent, "ask_question", {
      space_id: space.id,
      to: spaces.items[0]?.caller_person_id,
      question,
      options: [
        { label: "Refund the order", recommended: true },
        { label: "Keep the charge" },
      ],
      wait: false,
    }),
  );
  const onServer = async () =>
    cliRecord<RequestRecord>(
      await session.cli.run("request", "show", key, "--space", space.slug),
    );
  const inbox = new InboxPage(tab, web);
  const pane = tab.getByLabel("Selected record");
  const option = pane.getByRole("button", { name: /Refund the order/u });
  const undo = pane.getByRole("button", { name: "Undo", exact: true });
  const waiting = pane.getByText(
    "You’re offline. Your Undo hasn’t reached Lorebay yet.",
  );

  await inbox.open(org.slug);
  await inbox.select(question);

  await test.step("an Undo pressed offline is sent once back online", async () => {
    await option.click();
    await expect(undo).toBeVisible();
    await tab.context().setOffline(true);
    await undo.click();
    await expect(waiting).toBeVisible();
    await expect(option).toBeHidden();
    await tab.context().setOffline(false);
    await expect(option).toBeVisible({ timeout: 60_000 });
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
    await expect(
      pane.getByText(
        "Your Undo didn’t reach Lorebay in time, so your answer stands.",
      ),
    ).toBeVisible({ timeout: left + 10_000 });
    await expect(pane.getByText("Refund the order").first()).toBeVisible();
    await expect(option).toBeHidden();
    await expect(undo).toBeHidden();
    await tab.context().setOffline(false);
    await expect
      .poll(async () => (await onServer()).status, { timeout: left + 10_000 })
      .not.toBe("pending");
    await expect(option).toBeHidden();
    await expect(undo).toBeHidden();
  });
});
