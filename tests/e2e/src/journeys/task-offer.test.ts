import { expect, test } from "../fixtures";
import {
  agentNeeds,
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
import { expectLinkNotice } from "../pages/notices";
import { TaskPage } from "../pages/tasks";

test("core/spaces/tasks: Give a planned task to a teammate on the web", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(2);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      "surface.web_api",
      ...agentNeeds,
    ))
  )
    return;
  const owner = personAt(org, 0);
  const teammate = personAt(org, 1);
  const sender = await signIn(org, owner);
  const recipient = await signIn(org, teammate);
  const space = await spaceWith(sender, `Dispatch with ${owner.username}`, [
    [teammate, "contributor"],
  ]);
  const agent = await connect(org, owner, "Dispatch planner");
  await joinSpace(sender, agent, space, "Dispatch planner");
  const parent = toolRecord<{ task_id: string }>(
    await toolWrite(agent, "start_task", {
      space_id: space.id,
      title: "Plan the next dispatch",
    }),
  );
  const { key } = toolRecord<{ key: string }>(
    await toolWrite(agent, "create_task", {
      space_id: space.id,
      parent: parent.task_id,
      title: "Confirm the west route",
    }),
  );
  const web = org.web ?? discovery.bases.web;
  await sender.page.setViewportSize({ width: 390, height: 844 });
  await recipient.page.setViewportSize({ width: 390, height: 844 });
  await new TaskPage(sender.page, web).open(org.slug, space.slug, key);
  if (!test.needs("surface.space_pages")) {
    await expectLinkNotice(sender.page);
    return;
  }
  await sender.page
    .getByRole("button", { name: /more.*Confirm the west route/iu })
    .click();
  await sender.page.getByRole("menuitem", { name: "Give to someone…" }).click();
  await sender.page
    .getByRole("button", { name: "Choose a person", exact: true })
    .click();
  await sender.page
    .getByRole("option")
    .filter({ hasText: `@${teammate.username}` })
    .click();
  const note = "The crew has confirmed its pickup window.";
  await sender.page
    .getByRole("textbox", { name: "Note (optional)" })
    .fill(note);
  await sender.page.getByRole("button", { name: "Send offer" }).click();
  await expect(
    sender.page.getByText("Offered to", { exact: true }),
  ).toBeVisible();
  if (!test.needs("surface.inbox")) {
    await expectInboxUnreleased(recipient.page, web, org.slug);
    return;
  }
  const inbox = new InboxPage(recipient.page, web);
  await inbox.open(org.slug);
  await inbox.select("Will you take");
  await expect(recipient.page.getByText(note, { exact: true })).toBeVisible();
  await expect(
    recipient.page.getByRole("button", { name: "No thanks", exact: true }),
  ).toBeVisible();
  await inbox.decide("Take it");
  const undo = recipient.page.getByRole("button", {
    name: "Undo",
    exact: true,
  });
  await expect(undo.first()).toBeVisible();
  await new TaskPage(recipient.page, web).open(org.slug, space.slug, key);
  await expect(
    recipient.page.getByText("Taken by", { exact: true }),
  ).toBeVisible({ timeout: 60_000 });
  await expect(
    recipient.page.getByRole("heading", { name: /Connect your AI/u }),
  ).toBeVisible();
});
