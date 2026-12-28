import type { Locator, Page } from "@playwright/test";
import type { Discovery } from "@lorebay/web/api";

import type { Session } from "../fixtures";
import {
  agentNeeds,
  cliRecord,
  expectInboxUnreleased,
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

export const undoButton = (row: Locator) =>
  row.getByRole("button", { name: /^Undo\b/u });

export async function setupHeldAnswerInbox(args: {
  target: Target;
  discovery: Discovery;
  page: Page;
  signIn: (org: Org, person: Person) => Promise<Session>;
  connect: (org: Org, person: Person, name: string) => Promise<Agent>;
  needsInbox: () => boolean;
  questions: readonly string[];
}) {
  const org = await args.target.makeOrg(1);
  const gates = [...signInNeeds, "surface.web_api", ...agentNeeds] as const;
  if (
    !(await needsWithRefusals(
      { discovery: args.discovery, page: args.page, org },
      ...gates,
    ))
  )
    return undefined;
  const web = org.web ?? args.discovery.bases.web;
  const person = personAt(org, 0);
  const session = await args.signIn(org, person);
  const tab = session.page;
  if (!args.needsInbox()) {
    await expectInboxUnreleased(tab, web, org.slug);
    return undefined;
  }
  const space = await spaceWith(session, `Releases ${person.username}`);
  const scout = await args.connect(org, person, "Scout");
  const relay = await args.connect(org, person, "Relay");
  await joinSpace(session, scout, space, "Scout");
  await joinSpace(session, relay, space, "Relay");
  const me = toolRecord<{ items: readonly { caller_person_id: string }[] }>(
    await scout.call("list_spaces", {}),
  ).items[0]?.caller_person_id;
  const asked = [];
  for (const question of args.questions) {
    asked.push(
      toolRecord<{ id: string; key: string }>(
        await toolWrite(scout, "ask_question", {
          space_id: space.id,
          to: me,
          question,
          options: [
            { label: "Ship it", recommended: true },
            { label: "Hold it" },
          ],
          wait: false,
        }),
      ),
    );
  }
  const optionsOf = async (key: string) =>
    cliRecord<{ words: { options: readonly { id: string; label: string }[] } }>(
      await session.cli.run("request", "show", key, "--space", space.slug),
    ).words.options;
  return {
    org,
    web,
    session,
    tab,
    space,
    relay,
    asked,
    optionsOf,
    inbox: new InboxPage(tab, web),
    pane: tab.getByLabel("Selected record"),
  };
}
