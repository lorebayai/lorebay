import type { Page } from "@playwright/test";
import { expect, test, type Session } from "../fixtures";
import {
  agentNeeds,
  cliItems,
  cliRecord,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
} from "../flows";
import type { Org, Person, Target } from "../target";

test("web/agents/my-agents: Set up an agent before the first space", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const initial = await target.makeOrg(
    1,
    discovery.capabilities.org_join_prompt ? { own: true } : undefined,
  );
  if (
    !(await needsWithRefusals(
      { discovery, page, org: initial },
      ...signInNeeds,
      ...agentNeeds,
      "surface.web_api",
      "surface.my_agents",
    ))
  )
    return;
  const first = await signIn(initial, personAt(initial, 0));
  if (!test.needs("org_join_prompt")) {
    await first.page.goto(agentsAddress(initial, discovery.bases.web).href);
    await expect(offer(first.page)).toHaveCount(0);
    const agent = await connect(initial, personAt(initial, 0), "Codex");
    await expectOrgJoinUnavailable(
      discovery.bases.api,
      initial.slug,
      agent.token,
    );
    return;
  }
  const { org, person, session, owner, members } = await withoutMemberSpaces(
    { org: initial, session: first },
    target,
    signIn,
  );
  const address = agentsAddress(org, discovery.bases.web);
  await session.page.goto(address.href);
  await checkOfflineAndConnectOffer(session.page);
  const agent = await connect(org, person, "Codex");
  await session.page.goto(address.href);
  await session.page
    .getByRole("button", { name: "Set up with your agent", exact: true })
    .click();
  await copyAccountJoinPrompt(session.page);
  const joined = toolRecord<{ readonly join: string }>(
    await toolWrite(agent, "join_org", { name: "Harbor" }),
  );
  expect(joined.join).toBe("joined");
  await session.page.goto(address.href);
  await expectJoinedAgent(session.page);
  await spaceWith(owner, "Launch room", members);
  await session.page.reload();
  await expect(offer(session.page)).toHaveCount(0);
  if (!test.needs("surface.personal_spaces")) {
    address.searchParams.set("namespace", person.username);
    await session.page.goto(address.href);
    await expect(
      session.page.getByRole("button", {
        name: "Set up with your agent",
        exact: true,
      }),
    ).toHaveCount(0);
  }
});

const offer = (page: Page) =>
  page.getByRole("button", { name: "Set up with your agent", exact: true });

function agentsAddress(org: Org, web: string): URL {
  const address = new URL("/agents", org.web ?? web);
  address.searchParams.set("namespace", org.slug);
  return address;
}

// Some servers give a new org a first space with its people, so a second person leaves theirs.
async function withoutMemberSpaces(
  { org, session }: { org: Org; session: Session },
  target: Target,
  signIn: (org: Org, person: Person) => Promise<Session>,
) {
  if ((await memberSpaces(session)).length === 0)
    return {
      org,
      person: personAt(org, 0),
      session,
      owner: session,
      members: [],
    };
  const seeded = await target.makeOrg(2, { own: true });
  const person = personAt(seeded, 1);
  const member = await signIn(seeded, person);
  for (const { id } of await memberSpaces(member))
    cliRecord(await member.cli.run("space", "leave", id, "--yes"));
  expect(await memberSpaces(member)).toHaveLength(0);
  return {
    org: seeded,
    person,
    session: member,
    owner: await signIn(seeded, personAt(seeded, 0)),
    members: [[person, "contributor"]] as const,
  };
}

async function memberSpaces({ cli }: Session) {
  return cliItems<{ readonly id: string; readonly role?: string }>(
    await cli.run("space", "list"),
  ).filter(({ role }) => role !== undefined);
}

async function expectOrgJoinUnavailable(
  api: string,
  namespace: string,
  token: string,
) {
  const refused = await fetch(
    new URL(`v1/namespaces/${namespace}/join`, `${api}/`),
    {
      method: "POST",
      headers: {
        authorization: `Bearer ${token}`,
        "content-type": "application/json",
      },
      body: JSON.stringify({ name: "Harbor" }),
    },
  );
  expect(refused.status).toBe(501);
  expect(await refused.json()).toMatchObject({
    code: "server.feature_unsupported",
    exit_code: 7,
  });
}

async function checkOfflineAndConnectOffer(page: Page) {
  await expect(offer(page)).toBeVisible();
  await page.context().setOffline(true);
  await expect(
    page.getByRole("button", {
      name: "Set up with your agent",
      exact: true,
    }),
  ).toHaveCount(0);
  await page.context().setOffline(false);
  await page
    .getByRole("button", { name: "Set up with your agent", exact: true })
    .click();
  await expect(
    page.getByRole("heading", {
      name: "Add an agent",
      exact: true,
    }),
  ).toBeVisible();
  await page.getByRole("combobox", { name: "Tool" }).click();
  await page.getByRole("option", { name: "Codex" }).click();
  await expect(
    page.getByRole("button", { name: "Copy message", exact: true }),
  ).toBeVisible();
}

async function copyAccountJoinPrompt(page: Page) {
  await page.context().grantPermissions(["clipboard-write"]);
  const prompt = page.getByLabel("Prompt", { exact: true });
  await expect(prompt).toContainText("join_org");
  await expect(prompt).not.toContainText("code ");
  await page.getByRole("button", { name: "Copy prompt", exact: true }).click();
  await expect(
    page.getByRole("button", { name: "Copied", exact: true }),
  ).toBeVisible();
}

async function expectJoinedAgent(page: Page) {
  await expect(page.getByText("Harbor", { exact: true }).first()).toBeVisible();
  await expect(
    page.getByText("Idle · no space yet", { exact: true }).first(),
  ).toBeVisible();
}
