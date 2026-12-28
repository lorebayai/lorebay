import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliRecord,
  joinSpace,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
} from "../flows";

test("web/agents/joining: Refused Continue names no space", async ({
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
      ...agentNeeds,
    ))
  ) {
    return;
  }

  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const spaceName = "Private Archive Check";
  const space = await spaceWith(session, spaceName);
  const first = await connect(org, person, "Workbench");
  await joinSpace(session, first, space, "Alpha");

  const second = await connect(org, person, "Workbench");
  toolRecord(await second.call("get_session_start"));
  const { join_code } = cliRecord<{ join_code: string }>(
    await session.cli.run("space", "join-prompt", space.slug),
  );
  const waiting = toolRecord<{ short_link: string }>(
    await toolWrite(second, "join_space", { name: "Alpha", code: join_code }),
  );
  expect(waiting.short_link).toBeTruthy();

  await session.page.goto(waiting.short_link);
  await expect(
    session.page.getByRole("heading", { name: /Continue as Alpha/i }),
  ).toBeVisible();

  cliRecord(await session.cli.run("space", "archive", space.id, "--yes"));
  await session.page
    .getByRole("button", { name: /Continue as Alpha/i })
    .click();

  await expect(
    session.page.getByRole("heading", { name: "This link no longer works" }),
  ).toBeVisible();
  await expect(
    session.page.getByText("Ask your agent for a new one."),
  ).toBeVisible();
  await expect(
    session.page.getByRole("button", { name: /Continue/i }),
  ).toHaveCount(0);
  const body = await session.page.locator("body").innerText();
  expect(body).not.toContain(spaceName);
  expect(body).not.toContain("get_session_start");
  expect(body.toLowerCase()).not.toContain("archived");
});
