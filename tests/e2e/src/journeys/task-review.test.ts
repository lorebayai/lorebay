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
  type TaskRecord,
} from "../flows";
import { expectLinkNotice } from "../pages/notices";
import { TaskPage } from "../pages/tasks";

test("core/spaces/tasks: Review a result and its next attempt", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(3);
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
  const contributor = personAt(org, 1);
  const viewer = personAt(org, 2);
  const owners = await signIn(org, owner);
  const contributors = await signIn(org, contributor);
  const viewers = await signIn(org, viewer);
  const space = await spaceWith(owners, `Review ${owner.username}`, [
    [contributor, "contributor"],
    [viewer, "viewer"],
  ]);
  const { caller_person: ownerName } = cliRecord<{ caller_person: string }>(
    await owners.cli.run("space", "show", space.slug),
  );
  const builder = await connect(org, contributor, "Builder");
  await joinSpace(contributors, builder, space, "Builder");

  const evidenceLink = "https://checks.example.com/runs/onboarding-guide-v1";
  const checkWhat = "Onboarding links point to staging";
  const taskTitle = "Update the onboarding guide";
  const headline = "Updated the onboarding guide links for reviewers.";

  const finished =
    await test.step("the contributor's agent finishes a task for review", async () => {
      const task = toolRecord<{ task_id: string; key: string }>(
        await toolWrite(builder, "start_task", {
          space_id: space.id,
          title: taskTitle,
        }),
      );
      const record = toolRecord<TaskRecord>(
        await toolWrite(builder, "finish_task", {
          task_id: task.task_id,
          state: "done",
          review: true,
          result: {
            headline,
            verified: [
              {
                what: checkWhat,
                outcome: "pass",
                evidence: evidenceLink,
              },
            ],
          },
        }),
      );
      expect(record).toMatchObject({ state: "done", result_version: 1 });
      return task;
    });

  const web = org.web ?? discovery.bases.web;
  const ownerTasks = new TaskPage(owners.page, web);
  const viewerTasks = new TaskPage(viewers.page, web);

  if (!test.needs("surface.space_pages")) {
    await test.step("the unreleased task page shows the link notice", async () => {
      await ownerTasks.open(org.slug, space.slug, finished.key);
      await expectLinkNotice(owners.page);
    });
    return;
  }

  await test.step("the owner sees To review 1, opens the panel, and records Pass", async () => {
    await ownerTasks.openList(org.slug, space.slug);
    await ownerTasks.expectGroupCount("To review", 1);
    await ownerTasks.openTaskFromList(taskTitle);
    const panel = ownerTasks.panel();
    await ownerTasks.expectHeadline("Builder", headline, panel);
    await ownerTasks.openTested(panel);
    await ownerTasks.recordCheckPass(
      checkWhat,
      `${ownerName} checked this`,
      panel,
    );
  });

  await test.step("the viewer reads the persisted check without edit actions", async () => {
    await viewerTasks.open(org.slug, space.slug, finished.key);
    await viewerTasks.expectTitle(taskTitle);
    await viewerTasks.expectState("To review");
    await viewerTasks.expectViewerReadOnly(
      checkWhat,
      `${ownerName} checked this`,
      ownerName,
    );
  });
});
