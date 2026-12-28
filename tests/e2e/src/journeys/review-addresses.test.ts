import { expect, test } from "../fixtures";
import {
  agentNeeds,
  createEntry,
  joinSpace,
  needsWithRefusals,
  personAt,
  proposeEntryChange,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
  type TaskRecord,
} from "../flows";
import { TaskPage } from "../pages/tasks";

test("web/spaces/knowledge: Review both complete destinations in a folded proposal", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      ...agentNeeds,
      "surface.web_api",
      "surface.space_pages",
      "surface.focused_view",
    ))
  )
    return;

  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const space = await spaceWith(session, "Refund review");
  const before = "entry:policies/Returns for customers in the US";
  const after = before.replace("US", "UK");
  const body = `For refunds follow the process that is laid out by the support and finance leads in [Refund handbook](${before}).`;
  const entry = await createEntry(
    session,
    space,
    "policies/refunds.md",
    "Refund policy",
    body,
  );
  const agent = await connect(org, person, "Refund reviewer");
  await joinSpace(session, agent, space, "Refund reviewer");
  const task = toolRecord<TaskRecord>(
    await toolWrite(agent, "start_task", {
      space_id: space.id,
      title: "Update the refund handbook reference",
    }),
  );
  const request = await proposeEntryChange(
    agent,
    task.task_id,
    entry.id,
    entry.version,
    body.replace(before, after),
  );

  const taskPage = new TaskPage(session.page, org.web ?? discovery.bases.web);
  await taskPage.openAt(
    `${org.slug}/${space.slug}/tasks/${task.key}?request=${request.key}`,
  );
  const shown = (address: string) => address.replaceAll(" ", "[U+0020]");
  await expect(
    session.page.getByText(shown(before), { exact: true }),
  ).toBeVisible();
  await expect(
    session.page.getByText(shown(after), { exact: true }),
  ).toBeVisible();
});
