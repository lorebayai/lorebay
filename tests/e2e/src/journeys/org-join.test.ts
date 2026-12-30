import type { Page } from "@playwright/test";
import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliItems,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
} from "../flows";

test("web/agents/my-agents: Set up an agent before the first space", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(
    1,
    discovery.capabilities.org_join_prompt ? { own: true } : undefined,
  );
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      ...agentNeeds,
      "surface.web_api",
      "surface.my_agents",
    ))
  )
    return;
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const address = new URL("/agents", org.web ?? discovery.bases.web);
  address.searchParams.set("namespace", org.slug);
  await session.page.goto(address.href);
  if (!test.needs("org_join_prompt")) {
    await expect(offer(session.page)).toHaveCount(0);
    const agent = await connect(org, person, "Codex");
    await expectOrgJoinUnavailable(discovery.bases.api, org.slug, agent.token);
    return;
  }
  const spaces = cliItems<{ readonly role?: string }>(
    await session.cli.run("space", "list"),
  );
  expect(
    spaces.some(({ role }) => role !== undefined),
    "org_join_prompt journey requires a fresh org with no member spaces",
  ).toBe(false);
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
  await spaceWith(session, "Launch room");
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
      name: "Set up with your agent",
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
