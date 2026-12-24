import { test } from "../fixtures";
import {
  agentNeeds,
  browserSignInNeeds,
  needsWithRefusals,
  personAt,
  toolRecord,
} from "../flows";

test("web/account/accounts: Connect a tool that already says it posts in a shared channel", async ({
  target,
  discovery,
  page,
  connect,
}) => {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...browserSignInNeeds,
      ...agentNeeds,
    ))
  ) {
    return;
  }
  const person = personAt(org, 0);
  const agent = await connect(org, person, "Channel agent", "declared_team");
  toolRecord(await agent.call("get_session_start"));
});
