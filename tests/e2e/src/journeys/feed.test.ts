import type { Page } from "@playwright/test";

import { expect, test } from "../fixtures";
import * as flows from "../flows";

// A card can fill a moment after its task starts, and then waits behind "new · Show".
async function arrives(feed: Page, title: string): Promise<void> {
  await expect(async () => {
    const show = feed.getByRole("button", { name: /new · Show$/u });
    if (await show.isVisible()) await show.click();
    const card = feed.getByText(title, { exact: true });
    await expect(card).toBeVisible({ timeout: 1_000 });
  }).toPass();
}

test("web/catch-up/catch-up: Read every Feed card once after a refused read", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(2);
  if (
    !(await flows.needsWithRefusals(
      { discovery, page, org },
      ...flows.signInNeeds,
      "surface.web_api",
      ...flows.agentNeeds,
    )) ||
    !test.needs("surface.activity") ||
    !test.needs("surface.space_pages") ||
    !test.needs("surface.seen_state") ||
    !test.needs("surface.live")
  )
    return;
  const reader = await signIn(org, flows.personAt(org, 0));
  const person = flows.personAt(org, 1);
  const sponsor = await signIn(org, person);
  const space = await flows.spaceWith(reader, `Feed ${person.username}`, [
    [person, "contributor"],
  ]);
  const agent = await connect(org, person, "Writer");
  await flows.joinSpace(sponsor, agent, space, "Writer");
  const start = async (title: string) => {
    const task = { space_id: space.id, title };
    flows.toolRecord(await flows.toolWrite(agent, "start_task", task));
  };
  const feed = reader.page;
  const card = (title: string) => feed.getByText(title, { exact: true });

  await start("Read before");
  const web = org.web ?? discovery.bases.web;
  await feed.goto(`${web}/${org.slug}/${space.slug}/feed`);
  await arrives(feed, "Read before");
  await feed.getByRole("button", { name: "Display", exact: true }).click();
  await feed.getByRole("menuitem", { name: "Mark all seen" }).click();
  await expect(card("Read before")).toBeHidden();
  await start("Still unread");
  await feed.reload();
  await arrives(feed, "Still unread");
  // A hint replayed to the opening page can refresh it once, which drops a load in flight.
  await expect(async () => {
    await feed.getByRole("button", { name: "Earlier", exact: true }).click();
    await expect(card("Read before")).toBeVisible({ timeout: 2_000 });
  }).toPass();

  // A card read here stays on the page, and no later refresh would bring it back.
  const read = feed.getByRole("article", { name: /^Still unread/u });
  await read.getByRole("button", { name: /^More for /u }).click();
  await feed.getByRole("menuitem", { name: "Mark this card seen" }).click();
  await expect(read.getByRole("img", { name: "New change" })).toBeHidden();

  const states = /mode=card_states/u;
  await feed.route(states, (route) => route.fulfill({ status: 503 }));
  await start("Just arrived");
  await expect(
    feed.getByText("Couldn’t load earlier changes.").first(),
  ).toBeVisible();
  await expect(card("Still unread")).toBeVisible();

  await feed.unroute(states);
  // The refresh notice above has its own Try again; Earlier's comes last.
  await feed.getByRole("button", { name: "Try again" }).last().click();
  await feed.getByRole("button", { name: /new · Show$/u }).click();
  for (const title of ["Read before", "Still unread", "Just arrived"])
    await expect(card(title)).toHaveCount(1);
  await feed.getByRole("link", { name: "Just arrived" }).click();
  await expect(
    feed.getByRole("heading", { name: "Just arrived" }),
  ).toBeVisible();
});
