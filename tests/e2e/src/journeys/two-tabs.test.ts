import { at } from "../address";
import { expect, test } from "../fixtures";
import {
  agentNeeds,
  expectInboxUnreleased,
  inboxAddress,
  joinSpace,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
  type TaskRecord,
} from "../flows";
import { InboxPage } from "../pages/inbox";
import { Shell } from "../pages/shell";

test("web/shell/navigation: Approve in a tab while another tab shows my own namespace", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(2);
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
  const space = await spaceWith(session, `Tabs ${person.username}`);
  const agent = await connect(org, person, "Releaser");
  await joinSpace(session, agent, space, "Releaser");
  const spaces = toolRecord<{
    items: readonly { caller_person_id: string }[];
  }>(await agent.call("list_spaces", {}));
  const { task_id } = toolRecord<{ task_id: string }>(
    await toolWrite(agent, "start_task", {
      space_id: space.id,
      title: "Cut the release",
    }),
  );
  await toolWrite(agent, "ask_approval", {
    space_id: space.id,
    task_id,
    to: spaces.items[0]?.caller_person_id,
    action: "Publish the release",
    values: [{ name: "Version", value: "1" }],
  });
  const inbox = new InboxPage(tab, web);
  const shell = new Shell(tab, web);
  const orgInbox = inboxAddress(web, org.slug).href;

  await test.step("the Inbox opened without a namespace names mine", async () => {
    await inbox.open(org.slug);
    await tab.goto(at(web, "inbox").href);
    await expect(tab).toHaveURL(orgInbox);
  });

  await test.step("another tab shows my own namespace", async () => {
    const other = await tab.context().newPage();
    const remembered = other.waitForResponse(
      (response) =>
        response.url().endsWith("/web/current-tenant") && response.ok(),
    );
    await other.goto(inboxAddress(web, person.username).href);
    await remembered;
  });

  await test.step("the first tab links, approves and reloads in its org", async () => {
    const link = shell.areaLink("Inbox 1");
    await expect(link).toHaveAttribute(
      "href",
      new RegExp(`/inbox\\?namespace=${org.slug}$`, "u"),
    );
    await link.click();
    await expect(tab).toHaveURL(orgInbox);
    await inbox.select("Publish the release");
    await inbox.decide("Approve");
    await expect(
      tab.getByLabel("Selected record").getByRole("status"),
    ).toContainText("approved");
    await shell.expectNamespace(org.name);
    expect(new URL(tab.url()).searchParams.get("namespace")).toBe(org.slug);
    await expect
      .poll(
        async () =>
          toolRecord<TaskRecord>(await agent.call("get_task", { task_id })),
        { timeout: 60_000 },
      )
      .toMatchObject({ state: "working", waiting_requests: [] });
    await tab.reload();
    await shell.expectNamespace(org.name);
    expect(new URL(tab.url()).searchParams.get("namespace")).toBe(org.slug);
  });
});
