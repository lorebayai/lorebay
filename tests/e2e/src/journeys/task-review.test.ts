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
import { InboxPage } from "../pages/inbox";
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

  const evidenceLinkV2 = "https://checks.example.com/runs/onboarding-guide-v2";
  const checkWhatV2 = "Production redirect check after onboarding deploy";
  const headlineV2 =
    "Added the live production redirect check to the onboarding guide.";

  const web = org.web ?? discovery.bases.web;
  const ownerTasks = new TaskPage(owners.page, web);
  const contributorTasks = new TaskPage(contributors.page, web);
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
    await viewerTasks.expectNoVerdictsAnywhere(taskTitle);
  });

  const staleDecline =
    await test.step("the contributor sees only owners or admins may accept and opens a stale Decline form", async () => {
      // Suppress pushed SSE refreshes on this tab so its stale v1 Decline form stays open until submitted after the owner returns v1.
      await contributors.page.addInitScript(() => {
        const descriptor =
          Object.getOwnPropertyDescriptor(
            EventTarget.prototype,
            "addEventListener",
          ) ??
          Object.getOwnPropertyDescriptor(
            EventSource.prototype,
            "addEventListener",
          );
        const listen = descriptor?.value as
          | ((
              this: EventSource,
              type: string,
              listener: EventListenerOrEventListenerObject | null,
              options?: boolean | AddEventListenerOptions,
            ) => void)
          | undefined;
        if (!listen) return;
        function ignoreLiveUpdates(
          this: EventSource,
          type: string,
          listener: EventListenerOrEventListenerObject | null,
          options?: boolean | AddEventListenerOptions,
        ) {
          if (
            type === "hint" ||
            type === "resync" ||
            type === "end" ||
            type === "error"
          ) {
            return;
          }
          listen?.call(this, type, listener, options);
        }
        Object.defineProperty(EventSource.prototype, "addEventListener", {
          value: ignoreLiveUpdates,
          configurable: true,
          writable: true,
        });
      });
      await contributorTasks.open(org.slug, space.slug, finished.key);
      await expect(
        contributors.page.getByText(/An owner or admin of .* may accept it\./u),
      ).toBeVisible();
      await expect(
        contributors.page.getByRole("button", { name: /^Accept/u }),
      ).toHaveCount(0);
      return contributorTasks.openDeclineDialog(taskTitle, "Not needed");
    });

  await test.step("the owner requests changes in the panel and sees Returned 1", async () => {
    const panel = ownerTasks.panel();
    await ownerTasks.requestChanges(
      "Needs evidence",
      "Include the production redirect check.",
      panel,
    );
    await expect(panel).toContainText("Returned");
    await expect(panel).toContainText("Include the production redirect check.");
    await ownerTasks.closePanel();
    await ownerTasks.expectGroupCount("Returned", 1);
    await ownerTasks.expectText("Include the production redirect check.");
  });

  await test.step("the contributor's stale Decline hits the server conflict and keeps Returned", async () => {
    await staleDecline
      .getByRole("button", { name: "Decline result", exact: true })
      .click();
    await expect(
      contributors.page.getByText(/Nothing new was recorded\./u),
    ).toContainText(ownerName);
    await expect(
      contributors.page.getByRole("button", {
        name: "Decline result",
        exact: true,
      }),
    ).toHaveCount(0);
    await contributorTasks.expectState("Returned");
  });

  await test.step("the agent claims and finishes attempt 2 with a second result version", async () => {
    await toolWrite(builder, "claim_task", { task_id: finished.task_id });
    const record = toolRecord<TaskRecord>(
      await toolWrite(builder, "finish_task", {
        task_id: finished.task_id,
        state: "done",
        review: true,
        result: {
          headline: headlineV2,
          verified: [
            {
              what: checkWhatV2,
              outcome: "pass",
              evidence: evidenceLinkV2,
            },
          ],
        },
      }),
    );
    expect(record).toMatchObject({ state: "done", result_version: 2 });
  });

  await test.step("the owner compares version 1 and version 2 and accepts version 2", async () => {
    await ownerTasks.open(org.slug, space.slug, finished.key);
    await ownerTasks.expectState("To review");
    await ownerTasks.selectResultVersion("Version 1");
    await ownerTasks.expectState("Returned");
    await expect(
      owners.page.getByText(/Needs evidence/u).first(),
    ).toBeVisible();
    await expect(
      owners.page
        .getByText("Include the production redirect check.", { exact: false })
        .first(),
    ).toBeVisible();
    await ownerTasks.openTested();
    await expect(
      owners.page.getByText(`${ownerName} checked this`, { exact: true }),
    ).toBeVisible();
    await owners.page
      .getByRole("button", { name: new RegExp(checkWhat, "u") })
      .first()
      .click();
    await expect(
      owners.page.getByRole("button", { name: "Check this", exact: true }),
    ).toHaveCount(0);
    await expect(
      owners.page.getByRole("button", {
        name: /^(Accept|Request changes|Decline)/u,
      }),
    ).toHaveCount(0);

    await ownerTasks.selectResultVersion("Attempt 2 · Version 2");
    await ownerTasks.expectState("To review");
    await ownerTasks.expectHeadline("Builder", headlineV2);
    await ownerTasks.openTested();
    await expect(
      owners.page.getByText("Builder says it passes", { exact: true }),
    ).toBeVisible();
    await expect(
      owners.page.getByText(`${ownerName} checked this`, { exact: true }),
    ).toHaveCount(0);
    await owners.page
      .getByRole("button", { name: "Accept version 2", exact: true })
      .click();
    await ownerTasks.expectState("Accepted");

    await ownerTasks.open(org.slug, space.slug, finished.key);
    await ownerTasks.expectState("Accepted");
  });

  await test.step("the viewer sees Accepted and Earlier verdicts in Details without verdict or check actions", async () => {
    await viewerTasks.open(org.slug, space.slug, finished.key);
    await viewerTasks.expectState("Accepted");
    await viewers.page
      .getByRole("tab", { name: "Details", exact: true })
      .click();
    await viewers.page
      .getByRole("button", { name: /^Earlier verdicts/u })
      .click();
    await expect(
      viewers.page.getByText(/Needs evidence/u).first(),
    ).toBeVisible();
    await expect(
      viewers.page
        .getByText("Include the production redirect check.", { exact: false })
        .first(),
    ).toBeVisible();
    await viewerTasks.openTested();
    await viewers.page
      .getByRole("button", { name: new RegExp(checkWhatV2, "u") })
      .first()
      .click();
    await expect(
      viewers.page.getByRole("button", { name: "Check this", exact: true }),
    ).toHaveCount(0);
    await viewerTasks.expectNoVerdictsAnywhere(taskTitle);
  });

  await test.step("the owner accepts a Result from the Inbox", async () => {
    if (!test.needs("surface.inbox")) return;
    const task = toolRecord<{ task_id: string; key: string }>(
      await toolWrite(builder, "start_task", {
        space_id: space.id,
        title: "Ship the onboarding email",
      }),
    );
    const headline = "Updated the onboarding email links.";
    const finished = toolRecord<TaskRecord>(
      await toolWrite(builder, "finish_task", {
        task_id: task.task_id,
        state: "done",
        review: true,
        result: {
          headline,
          verified: [
            {
              what: checkWhatV2,
              outcome: "pass",
              evidence: evidenceLinkV2,
            },
          ],
        },
      }),
    );
    expect(finished).toMatchObject({ state: "done", result_version: 1 });
    const inbox = new InboxPage(owners.page, web);
    await inbox.open(org.slug);
    await inbox.select(headline);
    await expect(owners.page.getByLabel("Selected record")).toContainText(
      headline,
    );
    await inbox.decide("Accept version 1");
    await expect(
      owners.page.locator("[data-queue-row]").filter({ hasText: headline }),
    ).toBeHidden();
    await inbox.expectInAll(headline, "Accepted");
  });
});
