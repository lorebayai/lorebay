import type { Page } from "@playwright/test";

import { expect, test } from "../fixtures";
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
  type TaskRecord,
} from "../flows";
import { InboxPage } from "../pages/inbox";
import { expectLinkNotice } from "../pages/notices";
import { TaskPage } from "../pages/tasks";

async function suppressLiveUpdates(page: Page): Promise<void> {
  // Suppress pushed SSE refreshes on this tab so the open v1 sheet stays stale until submitted after the owner returns v1.
  await page.addInitScript(() => {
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
}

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
      const guideV1 = "# Onboarding guide\n\nStaging links verified.\n";
      toolRecord(
        await toolWrite(builder, "upload_file", {
          task_id: task.task_id,
          name: "onboarding-guide.md",
          description: "Onboarding guide draft",
          size: Buffer.byteLength(guideV1),
          content: guideV1,
          encoding: "utf-8",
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
    await expect(panel).toContainText("Staging links verified.");
    await ownerTasks.recordCheckPass(
      checkWhat,
      `${ownerName} checked this`,
      ownerTasks.reviewDock(panel),
    );
    const checked = cliRecord<{
      result: {
        verified_count: string;
        verified: readonly { state: string; state_line: string }[];
      };
    }>(
      await owners.cli.run("task", "show", finished.key, "--space", space.slug),
    );
    expect(checked.result.verified_count).toBe("1 of 1 checked");
    expect(checked.result.verified[0]).toMatchObject({
      state: "checked",
      state_line: `${ownerName} checked this`,
    });
  });

  await test.step("the viewer reads the task and persisted check without edit or verdict actions", async () => {
    await viewerTasks.open(org.slug, space.slug, finished.key);
    await viewerTasks.expectTitle(taskTitle);
    await viewerTasks.expectState("To review");
    await viewerTasks.expectViewerCheckReadOnly(
      checkWhat,
      `${ownerName} checked this`,
      ownerName,
    );
    await viewerTasks.expectNoVerdictsAnywhere(taskTitle);
  });

  const staleDecline =
    await test.step("the contributor sees only owners or admins may accept and prepares a stale Decline", async () => {
      await suppressLiveUpdates(contributors.page);
      await contributorTasks.open(org.slug, space.slug, finished.key);
      await expect(
        contributors.page.getByText(/An owner or admin of .* may accept it\./u),
      ).toBeVisible();
      await expect(
        contributors.page.getByRole("button", { name: /^Accept/u }),
      ).toHaveCount(0);
      const sheet = await contributorTasks.openMenuReviewSheet(taskTitle, 1);
      await expect(
        sheet.getByText(/An owner or admin of .* may accept it\./u),
      ).toBeVisible();
      await expect(sheet.getByRole("radio", { name: /^Accept/u })).toHaveCount(
        0,
      );
      await sheet.getByRole("radio", { name: "Decline", exact: true }).click();
      await sheet
        .getByRole("button", { name: "Not needed", exact: true })
        .click();
      await expect(
        sheet.getByRole("button", { name: "Decline", exact: true }),
      ).toBeEnabled();
      return sheet;
    });

  await test.step("the owner requests changes in the panel and sees Returned 1", async () => {
    const panel = ownerTasks.panel();
    await ownerTasks.requestChanges(
      1,
      "Needs evidence",
      "Include the production redirect check.",
      panel,
    );
    await expect(panel).toContainText("Returned");
    await expect(panel).toContainText("Needs evidence");
    await expect(panel).toContainText("Include the production redirect check.");
    await ownerTasks.closePanel();
    await ownerTasks.expectGroupCount("Returned", 1);
    await ownerTasks.expectText("Include the production redirect check.");
    const returned = cliRecord<{
      state: string;
      review: string;
      review_words: string;
      review_reason: string | null;
      verdicts: readonly {
        verdict: string;
        tag: string | null;
        reason: string | null;
        words: string;
      }[];
    }>(
      await owners.cli.run("task", "show", finished.key, "--space", space.slug),
    );
    expect(returned).toMatchObject({
      state: "done",
      review: "changes_requested",
      review_words: "returned",
      review_reason: "Include the production redirect check.",
    });
    expect(returned.verdicts.at(-1)).toMatchObject({
      verdict: "changes_requested",
      tag: "needs_evidence",
      reason: "Include the production redirect check.",
      words: `${ownerName} returned v1`,
    });
  });

  await test.step("the contributor's stale Decline hits the server conflict and keeps Returned", async () => {
    await staleDecline
      .getByRole("button", { name: "Decline", exact: true })
      .click();
    await expect(staleDecline).toBeHidden();
    const refused = contributors.page.locator('[data-outcome="refused"]');
    await expect(refused).toContainText("Nothing new was recorded.");
    await expect(refused).toContainText(ownerName);
    await contributorTasks.expectState("Returned");
    const kept = cliRecord<{ review: string }>(
      await owners.cli.run("task", "show", finished.key, "--space", space.slug),
    );
    expect(kept.review).toBe("changes_requested");
  });

  await test.step("the agent claims and finishes attempt 2 with a second result version", async () => {
    const claimed = toolRecord<{
      state: string;
      attempt: number;
      return_tag: string | null;
      return_reason: string | null;
    }>(await toolWrite(builder, "claim_task", { task_id: finished.task_id }));
    expect(claimed).toMatchObject({
      state: "working",
      attempt: 2,
      return_tag: "needs_evidence",
      return_reason: "Include the production redirect check.",
    });
    const guideV2 = "# Onboarding guide\n\nProduction redirect verified.\n";
    toolRecord(
      await toolWrite(builder, "upload_file", {
        task_id: finished.task_id,
        name: "onboarding-guide-v2.md",
        description: "Revised onboarding guide",
        size: Buffer.byteLength(guideV2),
        content: guideV2,
        encoding: "utf-8",
      }),
    );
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
    const reread = toolRecord<TaskRecord & { attempt: number }>(
      await builder.call("get_task", { task_id: finished.task_id }),
    );
    expect(reread).toMatchObject({
      state: "done",
      attempt: 2,
      result_version: 2,
    });
  });

  await test.step("the owner switches between version 1 and version 2 and accepts attempt 2", async () => {
    await ownerTasks.open(org.slug, space.slug, finished.key);
    await ownerTasks.expectState("To review");
    await expect(
      owners.page.getByRole("tab", {
        name: "onboarding-guide.md",
        exact: true,
      }),
    ).toBeVisible();
    const v2Tab = owners.page.getByRole("tab", {
      name: "onboarding-guide-v2.md",
      exact: true,
    });
    await expect(v2Tab).toBeVisible();
    await v2Tab.click();
    await ownerTasks.expectText("Production redirect verified.");

    const versions = await ownerTasks.openVersions("Version 2");
    const v2Option = versions.getByRole("button", { name: /^Version 2\b/u });
    await expect(v2Option).toContainText("attempt 2");
    await expect(v2Option).toHaveAttribute("aria-current", "true");
    const v1Option = versions.getByRole("button", { name: /^Version 1\b/u });
    await expect(v1Option).toContainText("attempt 1");
    await v1Option.click();
    await expect(versions).toBeHidden();

    const earlierNotice = owners.page.getByText(
      "Reading version 1 · version 2 is the latest",
      { exact: true },
    );
    await expect(earlierNotice).toBeVisible();
    const backToV2 = owners.page.getByRole("button", {
      name: "Back to version 2",
      exact: true,
    });
    await expect(backToV2).toBeVisible();
    await ownerTasks.expectState("Returned");
    await expect(
      owners.page.getByText(/Needs evidence/u).first(),
    ).toBeVisible();
    await expect(
      owners.page.getByText("Include the production redirect check.").first(),
    ).toBeVisible();
    await expect(
      owners.page.getByRole("tab", {
        name: "onboarding-guide.md",
        exact: true,
      }),
    ).toBeVisible();
    await ownerTasks.expectText("Staging links verified.");
    await expect(
      owners.page.getByRole("tab", {
        name: "onboarding-guide-v2.md",
        exact: true,
      }),
    ).toHaveCount(0);

    const v1Tested = await ownerTasks.openTested();
    await expect(
      v1Tested.getByText(`${ownerName} checked this`, { exact: true }),
    ).toBeVisible();
    await v1Tested
      .getByRole("button", { name: new RegExp(checkWhat, "u") })
      .first()
      .click();
    await expect(
      v1Tested.getByText(new RegExp(`${ownerName}\\s*·\\s*Passed`, "u")),
    ).toBeVisible();
    await expect(
      v1Tested.getByRole("button", { name: "Check this", exact: true }),
    ).toHaveCount(0);
    await ownerTasks.closePopover(v1Tested);

    await backToV2.click();
    await expect(earlierNotice).toBeHidden();
    await ownerTasks.expectState("To review");

    const v2Tested = await ownerTasks.openTested();
    await expect(
      v2Tested.getByText("Builder says it passes", { exact: true }),
    ).toBeVisible();
    await expect(
      v2Tested.getByText(`${ownerName} checked this`, { exact: true }),
    ).toHaveCount(0);
    await ownerTasks.closePopover(v2Tested);

    const details = await ownerTasks.openDetails();
    await expect(details.getByText("Attempt", { exact: true })).toBeVisible();
    await expect(
      details.getByRole("definition").filter({ hasText: /^2$/u }),
    ).toBeVisible();
    await expect(details.getByText(headlineV2, { exact: true })).toBeVisible();
    await details.getByRole("button", { name: /^Earlier verdicts/u }).click();
    await expect(details.getByText(/Needs evidence/u).first()).toBeVisible();
    await expect(
      details.getByText("Include the production redirect check.", {
        exact: true,
      }),
    ).toBeVisible();
    await ownerTasks.closeDetails(details);

    await ownerTasks.acceptVersion(2);
    await ownerTasks.expectState("Accepted");
    await ownerTasks.open(org.slug, space.slug, finished.key);
    await ownerTasks.expectState("Accepted");
    const accepted = cliRecord<{
      state: string;
      attempt: number;
      result_version: number;
      review: string;
    }>(
      await owners.cli.run("task", "show", finished.key, "--space", space.slug),
    );
    expect(accepted).toMatchObject({
      state: "done",
      attempt: 2,
      result_version: 2,
      review: "accepted",
    });
    // TODO(#1139): Exercise Compare / Changes view once served-page file diffing lands.
  });

  await test.step("the viewer sees Accepted and Earlier verdicts in Details without verdict or check actions", async () => {
    await viewerTasks.open(org.slug, space.slug, finished.key);
    await viewerTasks.expectState("Accepted");
    const details = await viewerTasks.openDetails();
    await details.getByRole("button", { name: /^Earlier verdicts/u }).click();
    await expect(details.getByText(/Needs evidence/u).first()).toBeVisible();
    await expect(
      details.getByText("Include the production redirect check.", {
        exact: true,
      }),
    ).toBeVisible();
    await viewerTasks.closeDetails(details);
    const tested = await viewerTasks.openTested();
    await tested
      .getByRole("button", { name: new RegExp(checkWhatV2, "u") })
      .first()
      .click();
    await expect(tested.getByText(/Builder\s*·\s*Claimed pass/u)).toBeVisible();
    await expect(
      tested.getByRole("button", { name: "Check this", exact: true }),
    ).toHaveCount(0);
    await viewerTasks.closePopover(tested);
    await viewerTasks.expectNoVerdictsAnywhere(taskTitle);
  });

  await test.step("the owner declines a result with a reason", async () => {
    const declined = toolRecord<{ task_id: string; key: string }>(
      await toolWrite(builder, "start_task", {
        space_id: space.id,
        title: "Draft the legacy FAQ",
      }),
    );
    const finishedDeclined = toolRecord<TaskRecord>(
      await toolWrite(builder, "finish_task", {
        task_id: declined.task_id,
        state: "done",
        review: true,
        result: {
          headline: "Drafted the legacy FAQ entries.",
          verified: [
            {
              what: "FAQ anchors match old route map",
              outcome: "pass",
              evidence: "https://checks.example.com/runs/legacy-faq",
            },
          ],
        },
      }),
    );
    expect(finishedDeclined).toMatchObject({
      state: "done",
      result_version: 1,
    });
    await ownerTasks.open(org.slug, space.slug, declined.key);
    await ownerTasks.expectState("To review");
    await ownerTasks.declineVersion(1, "Wrong approach");
    await ownerTasks.expectState("Declined");
    await expect(
      owners.page.getByText(/declined: wrong approach/u).first(),
    ).toBeVisible();
    await ownerTasks.open(org.slug, space.slug, declined.key);
    await ownerTasks.expectState("Declined");
    await expect(
      owners.page.getByText(/declined: wrong approach/u).first(),
    ).toBeVisible();
    const declinedRecord = cliRecord<{
      state: string;
      review: string;
      review_words: string;
      verdicts: readonly {
        verdict: string;
        decline_reason: string | null;
        words: string;
      }[];
    }>(
      await owners.cli.run("task", "show", declined.key, "--space", space.slug),
    );
    expect(declinedRecord).toMatchObject({
      state: "done",
      review: "declined",
      review_words: "declined",
    });
    expect(declinedRecord.verdicts.at(-1)).toMatchObject({
      verdict: "declined",
      decline_reason: "wrong_approach",
      words: "declined: wrong approach",
    });
    await ownerTasks.openList(org.slug, space.slug);
    await expect(
      owners.page.getByRole("button", { name: "2 done", exact: true }),
    ).toBeVisible();
    await expect(
      owners.page.getByRole("heading", { name: /^To review\b/u }),
    ).toHaveCount(0);
  });

  await test.step("the owner accepts a Result from the Inbox", async () => {
    if (!test.needs("surface.inbox")) {
      await expectInboxUnreleased(owners.page, web, org.slug);
      return;
    }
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
