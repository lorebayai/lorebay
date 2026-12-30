import { at } from "../address";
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

test("web/catch-up/inbox: clear a space filter on a phone from Display", async ({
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

  const spaceA = await spaceWith(session, `Refunds ${person.username}`);
  const spaceB = await spaceWith(session, `Shipping ${person.username}`);
  const agent = await connect(org, person, "Scout");
  await joinSpace(session, agent, spaceA, "Scout");
  await joinSpace(session, agent, spaceB, "Scout");
  const spaces = toolRecord<{
    items: readonly { caller_person_id: string }[];
  }>(await agent.call("list_spaces", {}));
  const to = spaces.items[0]?.caller_person_id;

  const questionA = "Should Scout refund the late order?";
  const questionB = "Should Scout expedite the replacement shipment?";
  await toolWrite(agent, "ask_question", {
    space_id: spaceA.id,
    to,
    question: questionA,
    options: [
      { label: "Refund the order", recommended: true },
      { label: "Keep the charge" },
    ],
    wait: false,
  });
  await toolWrite(agent, "ask_question", {
    space_id: spaceB.id,
    to,
    question: questionB,
    options: [
      { label: "Expedite shipment", recommended: true },
      { label: "Use standard mail" },
    ],
    wait: false,
  });

  await tab.setViewportSize({ width: 390, height: 844 });
  const address = at(web, "inbox");
  address.searchParams.set("namespace", org.slug);
  address.searchParams.set("space", spaceA.id);
  await tab.goto(address.href);

  await expect(
    tab.locator("[data-queue-row]", { hasText: questionA }),
  ).toBeVisible();
  await expect(
    tab.locator("[data-queue-row]", { hasText: questionB }),
  ).toBeHidden();

  const header = tab.getByRole("banner");
  const display = header.getByRole("button", {
    name: "Display (filters or options on)",
    exact: true,
  });
  await expect(display).toBeVisible();
  await display.click();

  const sheet = tab.getByRole("dialog", { name: "Display", exact: true });
  await expect(sheet).toBeVisible();
  await sheet.getByRole("button", { name: "Reset", exact: true }).click();
  await sheet.getByRole("button", { name: "Done", exact: true }).click();

  await expect(
    tab.locator("[data-queue-row]", { hasText: questionA }),
  ).toBeVisible();
  await expect(
    tab.locator("[data-queue-row]", { hasText: questionB }),
  ).toBeVisible();
});
