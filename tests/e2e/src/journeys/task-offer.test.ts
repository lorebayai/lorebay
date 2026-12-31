import { expect, test } from "../fixtures";
import {
  agentNeeds,
  expectInboxUnreleased,
  joinSpace,
  needsWithRefusals,
  personAt,
  planChildTask,
  signInNeeds,
  spaceWith,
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
  const title = "Confirm the west route";
  const {
    child: { key },
  } = await planChildTask(agent, space, "Plan the next dispatch", title);
  const web = org.web ?? discovery.bases.web;
  await sender.page.setViewportSize({ width: 390, height: 844 });
  await recipient.page.setViewportSize({ width: 390, height: 844 });
  const task = new TaskPage(sender.page, web);
  await task.open(org.slug, space.slug, key);
  if (!test.needs("surface.space_pages")) {
    await expectLinkNotice(sender.page);
    return;
  }
  const note = "The crew has confirmed its pickup window.";
  await task.sendOffer(title, teammate.username, note);
  await sender.page.getByRole("button", { name: "See details" }).click();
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
  const record = recipient.page.getByLabel("Selected record");
  await record.getByRole("button", { name: "See details" }).click();
  await expect(recipient.page.getByText(note, { exact: true })).toBeVisible();
  await recipient.page.keyboard.press("Escape");
  await record.getByRole("button", { name: "More answers" }).click();
  const answers = recipient.page.getByRole("dialog", {
    name: /Will you take/u,
  });
  await expect(
    answers.getByRole("button", { name: "No thanks", exact: true }),
  ).toBeVisible();
  await answers.getByRole("button", { name: "Take it", exact: true }).click();
  await expect(
    record.getByRole("heading", { name: "You answered" }),
  ).toBeVisible();
  await expect(
    record.getByRole("status").filter({ hasText: "Take it" }),
  ).toBeVisible();
  await new TaskPage(recipient.page, web).open(org.slug, space.slug, key);
  await expect(
    recipient.page.getByRole("heading", { name: /Connect your AI/u }),
  ).toBeVisible({ timeout: 60_000 });
  await recipient.page.getByRole("button", { name: "See details" }).click();
  await expect(
    recipient.page
      .getByRole("dialog", { name: "Details" })
      .getByText("Taken by", { exact: true })
      .first(),
  ).toBeVisible();
});
