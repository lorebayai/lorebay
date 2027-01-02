import type { Page } from "@playwright/test";
import type { Discovery } from "@lorebay/web/api";
import type { Session } from "../fixtures";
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
import type { Agent } from "../mcp";
import { InboxPage } from "../pages/inbox";
import type { Org, Person, Target } from "../target";

export const approvalQuestion = "Print the workshop handouts";

export async function setupApprovalOutcome({
  target,
  discovery,
  page,
  signIn,
  connect,
}: {
  target: Target;
  discovery: Discovery;
  page: Page;
  signIn: (org: Org, person: Person) => Promise<Session>;
  connect: (org: Org, person: Person, name: string) => Promise<Agent>;
}) {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      ...agentNeeds,
      "surface.web_api",
      "surface.live",
    ))
  )
    return;
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const web = org.web ?? discovery.bases.web;
  const space = await spaceWith(session, `Print approvals ${person.username}`);
  const agent = await connect(org, person, "Finch");
  await joinSpace(session, agent, space, "Finch");
  const { items } = toolRecord<{
    items: readonly { caller_person_id: string }[];
  }>(await agent.call("list_spaces", {}));
  const approval = toolRecord<{ id: string; key: string }>(
    await toolWrite(agent, "ask_approval", {
      space_id: space.id,
      to: items[0]?.caller_person_id,
      action: approvalQuestion,
      values: [{ name: "Quantity", value: "30" }],
    }),
  );
  const tab = session.page;
  return {
    org,
    web,
    space,
    agent,
    approval,
    tab,
    inbox: new InboxPage(tab, web),
  };
}
