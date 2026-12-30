import { expect, test } from "../fixtures";
import {
  agentNeeds,
  joinSpace,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
} from "../flows";
import { expectLinkNotice } from "../pages/notices";
import { FocusedRequestPage } from "../pages/request";

test("core/requests: Typed answer stays as unsent text when the request is withdrawn", async ({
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
      "surface.web_api",
      "surface.live",
      ...agentNeeds,
    ))
  )
    return;
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const space = await spaceWith(session, `Requests ${person.username}`, []);
  const focused = new FocusedRequestPage(
    session.page,
    org.web ?? discovery.bases.web,
  );
  const agent = await connect(org, person, "Scout");
  await joinSpace(session, agent, space, "Scout");
  const spaces = toolRecord<{ items: { caller_person_id: string }[] }>(
    await agent.call("list_spaces", {}),
  );
  const question = toolRecord<{ id: string; key: string }>(
    await toolWrite(agent, "ask_question", {
      space_id: space.id,
      to: spaces.items[0]?.caller_person_id,
      question: "Should Scout archive last quarter's notes?",
      options: [
        { label: "Archive them", recommended: true },
        { label: "Keep them" },
      ],
      wait: false,
    }),
  );
  if (!test.needs("surface.focused_view")) {
    await focused.openSpaceRequest(org.slug, space.slug, question.key);
    return expectLinkNotice(session.page);
  }
  await focused.openSpaceRequest(org.slug, space.slug, question.key);
  await session.page
    .getByRole("button", { name: /Write another answer/i })
    .click();
  const draft = "Wait until Friday so everyone reviews the summary first.";
  await session.page.getByRole("textbox").fill(draft);
  await toolWrite(agent, "withdraw_request", { request_id: question.id });
  await expect(
    session.page.getByText(
      "Scout withdrew this question. Your answer wasn’t sent.",
      { exact: true },
    ),
  ).toBeVisible();
  await expect(
    session.page.getByText("Not sent from this page", { exact: true }),
  ).toBeVisible();
  await expect(session.page.getByText(draft, { exact: true })).toBeVisible();
  await expect(
    session.page.getByRole("button", { name: "Copy", exact: true }),
  ).toBeVisible();
  await expect(
    session.page.getByRole("button", { name: "Send", exact: true }),
  ).toHaveCount(0);
});
