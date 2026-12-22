import { expect, test } from "../fixtures";
import * as flows from "../flows";
import { newIdempotencyKey } from "../idempotency";
import { expectLinkNotice } from "../pages/notices";
import { TaskPage } from "../pages/tasks";
test("core/spaces/tasks: Cancel an abandoned task from its page", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(1);
  const needs = [
    ...flows.signInNeeds,
    "surface.web_api",
    ...flows.agentNeeds,
  ] as const;
  if (!(await flows.needsWithRefusals({ discovery, page, org }, ...needs)))
    return;
  const person = flows.personAt(org, 0);
  const session = await signIn(org, person);
  const space = await flows.spaceWith(session, `Work ${person.username}`);
  const agent = await connect(org, person, "Writer");
  await flows.joinSpace(session, agent, space, "Writer");
  const title = "Draft the old roadmap";
  const { task_id, key } = flows.toolRecord<{ task_id: string; key: string }>(
    await flows.toolWrite(agent, "start_task", { space_id: space.id, title }),
  );
  const view = new TaskPage(session.page, org.web ?? discovery.bases.web);
  const renamed = `${space.slug}-renamed`;
  const route = `v1/namespaces/${org.slug}/spaces/${space.id}`;
  await flows.asPerson(discovery, session, route, {
    method: "PATCH",
    headers: {
      "content-type": "application/json",
      "idempotency-key": newIdempotencyKey(),
    },
    body: JSON.stringify({ slug: renamed }),
  });
  if (!test.needs("surface.space_pages")) {
    await view.open(org.slug, renamed, key);
    return expectLinkNotice(session.page);
  }
  const claim = async () => {
    const read = await agent.call("get_task", { task_id });
    return flows.toolRecord<{ claim: { lapsed: boolean } }>(read).claim.lapsed;
  };
  const timeout = target.facts.timers.claim_lease + 30_000;
  test.setTimeout(target.facts.timers.claim_lease + 120_000);
  await expect.poll(claim, { timeout }).toBe(true);
  const old = `${org.slug}/${space.slug}`;
  await view.openAt(old, `${org.slug}/${renamed}?notice=moved`);
  await expectLinkNotice(session.page);
  await view.open(org.slug, renamed, key);
  const dialog = await view.openCancel(title);
  await view.cancelReason(dialog).fill("The roadmap moved");
  await view.previewCancel(dialog, key);
  await view.confirmCancel(dialog);
  await view.expectState("Canceled");
});
