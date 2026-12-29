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
import { expectLinkNotice } from "../pages/notices";
import { TaskPage } from "../pages/tasks";

test("core/spaces/tasks: Record Pass on a result check", async ({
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

  const owner = personAt(org, 0);
  const session = await signIn(org, owner);
  const space = await spaceWith(session, `Review ${owner.username}`);
  const { caller_person: name } = cliRecord<{ caller_person: string }>(
    await session.cli.run("space", "show", space.slug),
  );
  const agent = await connect(org, owner, "Builder");
  await joinSpace(session, agent, space, "Builder");
  const { task_id, key } = toolRecord<{ task_id: string; key: string }>(
    await toolWrite(agent, "start_task", {
      space_id: space.id,
      title: "Update the onboarding guide",
    }),
  );
  const check = "Onboarding links point to staging";
  toolRecord(
    await toolWrite(agent, "finish_task", {
      task_id,
      state: "done",
      review: true,
      result: {
        headline: "Updated the onboarding guide links.",
        verified: [
          {
            what: check,
            outcome: "pass",
            evidence: "https://checks.example.com/runs/onboarding-guide",
          },
        ],
      },
    }),
  );

  const view = new TaskPage(session.page, org.web ?? discovery.bases.web);
  await view.open(org.slug, space.slug, key);
  if (!test.needs("surface.space_pages")) {
    await expectLinkNotice(session.page);
    return;
  }
  const receipt = `${name} checked this`;
  await view.recordCheckPass(check, receipt);
  const saved = cliRecord<{ result: { verified: readonly object[] } }>(
    await session.cli.run("task", "show", key, "--space", space.slug),
  );
  expect(saved.result.verified[0]).toMatchObject({
    state: "checked",
    state_line: receipt,
  });
});

test("core/spaces/tasks: Read the rest before Looks good on two files", async ({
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

  const owner = personAt(org, 0);
  const session = await signIn(org, owner);
  const space = await spaceWith(session, `Two files ${owner.username}`);
  const agent = await connect(org, owner, "Builder");
  await joinSpace(session, agent, space, "Builder");
  const first = toolRecord<{ file_id: string }>(
    await toolWrite(agent, "save_file", {
      space_id: space.id,
      name: "summary.md",
      content: Array.from(
        { length: 80 },
        (_, i) => `Paragraph ${String(i + 1)}.`,
      ).join("\n\n"),
    }),
  );
  const second = toolRecord<{ file_id: string }>(
    await toolWrite(agent, "save_file", {
      space_id: space.id,
      name: "appendix.md",
      content: Array.from(
        { length: 80 },
        (_, i) => `Appendix ${String(i + 1)}.`,
      ).join("\n\n"),
    }),
  );
  const { task_id, key } = toolRecord<{ task_id: string; key: string }>(
    await toolWrite(agent, "start_task", {
      space_id: space.id,
      title: "Review two result files",
    }),
  );
  toolRecord(
    await toolWrite(agent, "finish_task", {
      task_id,
      state: "done",
      review: true,
      result: {
        headline: "Two documents are ready.",
        deliverables: [
          { file_id: first.file_id, role: "requested" },
          { file_id: second.file_id, role: "requested" },
        ],
      },
    }),
  );

  const view = new TaskPage(session.page, org.web ?? discovery.bases.web);
  await view.open(org.slug, space.slug, key);
  if (!test.needs("surface.space_pages")) {
    await expectLinkNotice(session.page);
    return;
  }
  const bar = session.page.locator("[data-result-decision-bar]");
  await expect(bar.getByRole("button", { name: "Looks good" })).toHaveCount(0);
  await expect(
    bar.getByRole("button", { name: "Read the rest" }),
  ).toBeVisible();
  const before = cliRecord<{ review: string | null }>(
    await session.cli.run("task", "show", key, "--space", space.slug),
  );
  expect(before.review).not.toBe("accepted");
  await view.acceptVersion(1);
  const after = cliRecord<{ review: string | null }>(
    await session.cli.run("task", "show", key, "--space", space.slug),
  );
  expect(after.review).toBe("accepted");
});
