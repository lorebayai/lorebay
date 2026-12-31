import type { Request } from "@playwright/test";

import { expect, test } from "../fixtures";
import * as flows from "../flows";
import { newIdempotencyKey } from "../idempotency";
import { expectLinkNotice } from "../pages/notices";
import { FocusedRequestPage } from "../pages/request";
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
  const lease = target.facts.timers["tasks.claim_lease"];
  const timeout = lease + 30_000;
  test.setTimeout(lease + 120_000);
  await expect.poll(claim, { timeout }).toBe(true);
  const old = `${org.slug}/${space.slug}`;
  const now = `${org.slug}/${renamed}`;
  const moved = session.page.getByText("This space moved.", { exact: true });
  if (test.needs("surface.overview")) {
    await view.openAt(old, now);
    await expect(moved).toBeVisible();
    await view.openAt(`${now}/tasks`);
  } else {
    await view.openAt(old, `${now}/goals`);
    await expect(moved).toBeVisible();
    await view.openAt(`${now}/tasks`);
  }
  await expect(
    session.page.getByRole("link", { name: new RegExp(title) }),
  ).toBeVisible();
  const countPageLoads = (taskKey: string) => {
    const requests: Request[] = [];
    const record = (request: Request) => {
      const url = new URL(request.url());
      const type = request.resourceType();
      if (
        url.pathname.endsWith(`/tasks/${taskKey}`) &&
        (type === "document" || type === "fetch") &&
        request.redirectedFrom() === null &&
        request.headers()["next-router-prefetch"] === undefined
      )
        requests.push(request);
    };
    session.page.on("request", record);
    return { requests, stop: () => session.page.off("request", record) };
  };
  const moves = countPageLoads(key);
  try {
    await view.openAt(`${old}/tasks/${key}`, `${now}/tasks/${key}`);
    await expect(moved).toBeVisible();
  } finally {
    moves.stop();
  }
  expect(
    moves.requests.filter((request) => request.resourceType() === "document"),
  ).toHaveLength(1);
  expect(moves.requests.length).toBeLessThanOrEqual(3);
  await view.openAt(`${old}/tasks`, `${now}/tasks`);
  await expect(moved).toBeVisible();
  await session.page.reload();
  await expect(
    session.page.getByRole("link", { name: new RegExp(title) }),
  ).toBeVisible();
  await expect(moved).toHaveCount(0);
  await session.page.getByRole("link", { name: new RegExp(title) }).click();
  await expect(session.page).toHaveURL(
    new RegExp(`/${now}/tasks/${key}$`, "u"),
  );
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
  await view.sendReason(dialog).click();
  await view.expectState("Canceled");

  if (!test.needs("surface.focused_view")) return;
  await test.step("a request drawer opens and closes without reloading the task page", async () => {
    const asking = flows.toolRecord<{ task_id: string; key: string }>(
      await flows.toolWrite(agent, "start_task", {
        space_id: space.id,
        title: "Draft the new roadmap",
      }),
    );
    const spaces = flows.toolRecord<{
      items: { caller_person_id: string }[];
    }>(await agent.call("list_spaces", {}));
    const question = flows.toolRecord<{ key: string }>(
      await flows.toolWrite(agent, "ask_question", {
        space_id: space.id,
        task_id: asking.task_id,
        to: spaces.items[0]?.caller_person_id,
        question: "Which quarter should the roadmap start in?",
        options: [{ label: "This quarter" }, { label: "Next quarter" }],
        wait: true,
      }),
    );
    await view.open(org.slug, renamed, asking.key);
    const card = view.waitingCard();
    await card.getByRole("button", { name: /Write another answer/u }).click();
    await card.getByRole("textbox").fill("After the launch");
    const drawer = new FocusedRequestPage(
      session.page,
      org.web ?? discovery.bases.web,
    );
    const loads = countPageLoads(asking.key);
    const details = card.getByRole("button", {
      name: "See details",
      exact: true,
    });
    if ((await details.getAttribute("aria-expanded")) !== "true") {
      await details.click();
    }
    await card
      .getByRole("link", { name: new RegExp(question.key, "u") })
      .first()
      .click();
    await expect(drawer.drawer()).toBeVisible();
    await drawer.pressEscapeToCloseDrawer();
    await expect(session.page).not.toHaveURL(/[?&]request=/u);
    await expect(card.getByRole("textbox")).toHaveValue("After the launch");
    expect(
      loads.requests.filter((request) => request.resourceType() === "document"),
    ).toHaveLength(0);
    expect(loads.requests.length).toBeLessThanOrEqual(6);
  });
});
