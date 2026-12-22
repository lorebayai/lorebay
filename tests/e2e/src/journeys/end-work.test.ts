import type { Request } from "@playwright/test";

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
  const now = `${org.slug}/${renamed}`;
  const moved = session.page.getByText("This space moved.", { exact: true });
  await view.openAt(old, now);
  await expect(moved).toBeVisible();
  await expectLinkNotice(session.page);
  await expect(session.page.getByText(/notice=moved/u)).toHaveCount(0);
  const requests: Request[] = [];
  const record = (request: Request) => {
    const url = new URL(request.url());
    const type = request.resourceType();
    if (
      url.pathname.endsWith(`/tasks/${key}`) &&
      (type === "document" || type === "fetch") &&
      request.redirectedFrom() === null &&
      request.headers()["next-router-prefetch"] === undefined
    )
      requests.push(request);
  };
  session.page.on("request", record);
  try {
    await view.openAt(`${old}/tasks/${key}`, `${now}/tasks/${key}`);
    await expect(moved).toBeVisible();
  } finally {
    session.page.off("request", record);
  }
  expect(
    requests.filter((request) => request.resourceType() === "document"),
  ).toHaveLength(1);
  expect(requests.length).toBeLessThanOrEqual(3);
  await view.openAt(`${old}/tasks`, `${now}/tasks`);
  await expect(moved).toBeVisible();
  await session.page.reload();
  await expect(
    session.page.getByRole("link", { name: new RegExp(title) }),
  ).toBeVisible();
  await expect(moved).toHaveCount(0);
  const panel = await view.openPanel(key, title);
  await view.closePanel(panel, `${now}/tasks`);
  await expect(moved).toHaveCount(0);
  await view.openAt(
    `${old}/knowledge?view=review`,
    `${now}/knowledge?view=review`,
  );
  await expect(moved).toBeVisible();
  await session.page.getByRole("button", { name: "Back to Knowledge" }).click();
  await expect(moved).toHaveCount(0);
  await view.open(org.slug, renamed, key);
  const dialog = await view.openCancel(title);
  await view.cancelReason(dialog).fill("The roadmap moved");
  await view.previewCancel(dialog, key);
  await view.confirmCancel(dialog);
  await view.expectState("Canceled");
});
