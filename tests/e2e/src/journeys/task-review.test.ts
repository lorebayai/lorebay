import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliItems,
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
  const org = await target.makeOrg(2);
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
  const reviewer = personAt(org, 1);
  const session = await signIn(org, owner);
  const space = await spaceWith(session, `Two files ${owner.username}`, [
    [reviewer, "contributor"],
  ]);
  const agent = await connect(org, owner, "Builder");
  await joinSpace(session, agent, space, "Builder");
  const { task_id, key } = toolRecord<{ task_id: string; key: string }>(
    await toolWrite(agent, "start_task", {
      space_id: space.id,
      title: "Review two result files",
    }),
  );
  for (const [name, label] of [
    ["summary.md", "Paragraph"],
    ["appendix.md", "Appendix"],
  ] as const) {
    toolRecord(
      await toolWrite(agent, "upload_file", {
        task_id,
        name,
        description: `Review ${name}`,
        role: "requested",
        encoding: "utf-8",
        content: Array.from(
          { length: 80 },
          (_, i) => `${label} ${String(i + 1)}.`,
        ).join("\n\n"),
      }),
    );
  }
  const roster = cliItems<{ person: { id: string; username: string } }>(
    await session.cli.run("member", "list", "--space", space.slug),
  );
  const reviewerId = roster.find(
    (item) => item.person.username === reviewer.username,
  )?.person.id;
  if (!reviewerId) {
    throw new Error("Expected reviewer in member list.");
  }
  toolRecord(
    await toolWrite(agent, "finish_task", {
      task_id,
      state: "done",
      reviewer: reviewerId,
      result: { headline: "Two documents are ready." },
    }),
  );
  const assigned = cliRecord<{
    review_request: { waits_on: { id: string } | null } | null;
  }>(await session.cli.run("task", "show", key, "--space", space.slug));
  expect(assigned.review_request?.waits_on?.id).toBe(reviewerId);

  const reviewerSession = await signIn(org, reviewer);

  const view = new TaskPage(
    reviewerSession.page,
    org.web ?? discovery.bases.web,
  );
  await view.open(org.slug, space.slug, key);
  if (!test.needs("surface.space_pages")) {
    await expectLinkNotice(reviewerSession.page);
    return;
  }
  const bar = reviewerSession.page.locator("[data-result-decision-bar]");
  const readRest = bar.getByRole("button", { name: "Read the rest" });
  const looksGood = bar.getByRole("button", { name: "Looks good" });
  await expect(looksGood).toHaveCount(0);
  await expect(readRest).toBeVisible();
  // Read the first file to its end; acceptance stays locked until the second file is read.
  const firstTab = reviewerSession.page.getByRole("tab", {
    name: "summary.md",
  });
  for (let step = 0; step < 25; step += 1) {
    if (
      (await reviewerSession.page
        .getByRole("tab", { name: "appendix.md" })
        .getAttribute("aria-selected")) === "true"
    )
      break;
    await expect(looksGood).toHaveCount(0);
    await readRest.click();
  }
  await expect(firstTab).toBeVisible();
  await expect(
    reviewerSession.page.getByRole("tab", { name: "appendix.md" }),
  ).toHaveAttribute("aria-selected", "true");
  for (let step = 0; step < 25 && (await readRest.isVisible()); step += 1) {
    await readRest.click();
  }
  await expect(looksGood).toBeVisible();
  const before = cliRecord<{ review: string | null }>(
    await reviewerSession.cli.run("task", "show", key, "--space", space.slug),
  );
  expect(before.review).not.toBe("accepted");

  await test.step("the verdict bar shows the check and its outcome", async () => {
    const tab = reviewerSession.page;
    const release = Promise.withResolvers<undefined>();
    let lostKey: string | undefined;
    let writes = 0;
    await tab.route("**/*", async (route) => {
      const request = route.request();
      const body = request.headers()["next-action"] && request.postData();
      if (body?.includes('"verdict":"accepted"')) {
        writes++;
        if (writes === 1) {
          lostKey = /"idempotencyKey":"([^"]+)"/u.exec(body)?.[1];
          await route.abort("connectionreset");
          return;
        }
      }
      if (lostKey && body?.includes(`"key":"${lostKey}"`))
        await release.promise;
      await route.fallback();
    });
    try {
      await looksGood.press("Enter");
      await expect(
        bar.getByText("Checking whether your decision reached Lorebay."),
      ).toBeVisible();
      await expect(looksGood).toBeDisabled();
    } finally {
      release.resolve(undefined);
    }
    await expect(
      bar.getByText("Your decision didn’t arrive. Choose again."),
    ).toBeVisible();
    await expect(looksGood).toBeEnabled();
    expect(writes).toBe(1);
    await tab.unrouteAll({ behavior: "wait" });
  });

  await looksGood.press("Enter");
  await expect(
    bar.getByRole("button", {
      name: /^(?:Looks good|Read the rest|Ask for changes)/u,
    }),
  ).toHaveCount(0, { timeout: 5000 });
  const after = cliRecord<{ review: string | null }>(
    await reviewerSession.cli.run("task", "show", key, "--space", space.slug),
  );
  expect(after.review).toBe("accepted");
});

test("core/spaces/tasks: Stale version refusal moves to version 2 and accepts it", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(2);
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
  const reviewer = personAt(org, 1);
  const session = await signIn(org, owner);
  const space = await spaceWith(session, `Stale review ${owner.username}`, [
    [reviewer, "contributor"],
  ]);
  const agent = await connect(org, owner, "Builder");
  await joinSpace(session, agent, space, "Builder");
  const { task_id, key } = toolRecord<{ task_id: string; key: string }>(
    await toolWrite(agent, "start_task", {
      space_id: space.id,
      title: "Review revised result",
    }),
  );
  const roster = cliItems<{ person: { id: string; username: string } }>(
    await session.cli.run("member", "list", "--space", space.slug),
  );
  const reviewerId = roster.find(
    (item) => item.person.username === reviewer.username,
  )?.person.id;
  if (!reviewerId) {
    throw new Error("Expected reviewer in member list.");
  }
  toolRecord(
    await toolWrite(agent, "upload_file", {
      task_id,
      name: "summary.md",
      description: "First version summary",
      role: "requested",
      encoding: "utf-8",
      content: "Version 1 summary.",
    }),
  );
  toolRecord(
    await toolWrite(agent, "finish_task", {
      task_id,
      state: "done",
      reviewer: reviewerId,
      result: { headline: "Version 1 ready." },
    }),
  );

  const reviewerSession = await signIn(org, reviewer);
  // Hold live updates so version 1 stays on screen until the first acceptance fails.
  await reviewerSession.page.route("**/web/live?*", () => {});
  const view = new TaskPage(
    reviewerSession.page,
    org.web ?? discovery.bases.web,
  );
  await view.open(org.slug, space.slug, key);
  if (!test.needs("surface.space_pages")) {
    await expectLinkNotice(reviewerSession.page);
    return;
  }
  const bar = reviewerSession.page.locator("[data-result-decision-bar]");
  const looksGood = bar.getByRole("button", { name: "Looks good" });
  await expect(looksGood).toBeVisible();
  await expect(
    reviewerSession.page.getByText("Version 1 summary."),
  ).toBeVisible();

  await reviewerSession.cli.run(
    "task",
    "return",
    key,
    "--space",
    space.slug,
    "--version",
    "1",
    "--reason",
    "Send version 2.",
  );
  toolRecord(await toolWrite(agent, "claim_task", { task_id }));
  toolRecord(
    await toolWrite(agent, "upload_file", {
      task_id,
      name: "summary.md",
      description: "Second version summary",
      role: "requested",
      encoding: "utf-8",
      content: "Version 2 summary.",
    }),
  );
  toolRecord(
    await toolWrite(agent, "finish_task", {
      task_id,
      state: "done",
      reviewer: reviewerId,
      result: { headline: "Version 2 ready." },
    }),
  );
  const assignedV2 = cliRecord<{
    result_version: number;
    review_request: { waits_on: { id: string } | null } | null;
  }>(await session.cli.run("task", "show", key, "--space", space.slug));
  expect(assignedV2.result_version).toBe(2);
  expect(assignedV2.review_request?.waits_on?.id).toBe(reviewerId);

  await looksGood.click();
  await expect(
    bar.getByText(/result is at v2; the answer was for v1/u),
  ).toBeVisible();
  await expect(
    reviewerSession.page.getByText("Version 2 summary."),
  ).toBeVisible();
  await expect(looksGood).toBeVisible();
  await looksGood.press("Enter");
  await expect(
    bar.getByRole("button", {
      name: /^(?:Looks good|Read the rest|Ask for changes)/u,
    }),
  ).toHaveCount(0, { timeout: 5000 });
  const after = cliRecord<{ review: string | null; result_version: number }>(
    await reviewerSession.cli.run("task", "show", key, "--space", space.slug),
  );
  expect(after.result_version).toBe(2);
  expect(after.review).toBe("accepted");
});
