import { expect, test } from "../fixtures";
import {
  agentNeeds,
  asPerson,
  cliRecord,
  joinSpace,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolRefusal,
  toolWrite,
  type TaskRecord,
  type TaskResultRecord,
} from "../flows";
import { newIdempotencyKey } from "../idempotency";
import { InboxPage } from "../pages/inbox";
import { expectLinkNotice } from "../pages/notices";
import { FocusedRequestPage } from "../pages/request";
import { TaskPage } from "../pages/tasks";

test("core/spaces/tasks: End work that isn't needed, with its reason", async ({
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

  const person = personAt(org, 0);
  const viewer = personAt(org, 1);
  const session = await signIn(org, person);
  const space = await spaceWith(session, `Endings ${person.username}`, [
    [viewer, "viewer"],
  ]);
  const agent = await connect(org, person, "Finisher");
  await joinSpace(session, agent, space, "Finisher");
  const start = async (title: string) =>
    toolRecord<{ task_id: string; key: string }>(
      await toolWrite(agent, "start_task", { space_id: space.id, title }),
    );

  const [done, failed, canceled] =
    await test.step("the agent ends work three ways", async () => {
      const done = await start("Fix the login typo");
      const failed = await start("Upgrade the database");
      const canceled = await start("Draft the old roadmap");
      toolRefusal(
        await toolWrite(agent, "finish_task", {
          task_id: done.task_id,
          result: { next: "Fixed the typo on the sign-in page." },
          state: "done",
        }),
      );
      const doneResultInput = {
        headline: "Fixed the typo on the sign-in page.",
        next: "Updated the label on the sign-in form.",
      };
      const doneResult: TaskResultRecord = {
        headline: doneResultInput.headline,
        deliverables: [],
        decisions: [],
        verified: [],
        open: [],
        next: doneResultInput.next,
        confidence: null,
        empty_sections: [
          "deliverables",
          "decisions",
          "verified",
          "open",
          "confidence",
        ],
      };
      expect(
        toolRecord<TaskRecord>(
          await toolWrite(agent, "finish_task", {
            task_id: done.task_id,
            result: doneResultInput,
            state: "done",
          }),
        ).state,
      ).toBe("done");
      const failedReason = "The migration timed out";
      const failedDetails = {
        tried: "Ran the schema upgrade twice against staging.",
        needs: "A larger lock timeout window.",
        next: "Schedule the migration during maintenance.",
      };
      expect(
        toolRecord<TaskRecord>(
          await toolWrite(agent, "finish_task", {
            task_id: failed.task_id,
            state: "failed",
            reason: failedReason,
            ...failedDetails,
          }),
        ).state,
      ).toBe("failed");
      const canceledReason = "The roadmap moved";
      const sideEffects = "Archived the draft roadmap note.";
      expect(
        toolRecord<TaskRecord>(
          await toolWrite(agent, "cancel_task", {
            task_id: canceled.task_id,
            reason: { code: "not_needed", words: canceledReason },
            side_effects: sideEffects,
          }),
        ).state,
      ).toBe("canceled");
      return [
        { ...done, state: "done", result: doneResult },
        { ...failed, state: "failed", reason: failedReason, ...failedDetails },
        {
          ...canceled,
          state: "canceled",
          reason: canceledReason,
          sideEffects,
        },
      ] as const;
    });

  const ended = [done, failed, canceled];
  await test.step("ended work stays ended", async () => {
    // TODO(#1118): Exercise the next attempt after a reviewer requests changes.
    for (const { task_id } of ended) {
      toolRefusal(await toolWrite(agent, "claim_task", { task_id }));
      toolRefusal(
        await toolWrite(agent, "change_task", { task_id, title: "Reopen" }),
      );
    }
    toolRefusal(
      await toolWrite(agent, "add_checkpoint", {
        task_id: canceled.task_id,
        headline: "Drafted the roadmap",
      }),
    );
    for (const { task_id, state } of ended) {
      expect(
        toolRecord<TaskRecord>(await agent.call("get_task", { task_id })).state,
      ).toBe(state);
    }
  });

  const waitingTitle = "Choose the status page host";
  const spaces = toolRecord<{
    items: readonly { caller_person_id: string }[];
  }>(await agent.call("list_spaces", {}));
  const deciderId = spaces.items[0]?.caller_person_id;
  const [waiting, lapsed, resumed] =
    await test.step("the agent asks about one task and goes quiet on two", async () => {
      const waiting = await start(waitingTitle);
      const question = toolRecord<{ key: string }>(
        await toolWrite(agent, "ask_question", {
          space_id: space.id,
          to: deciderId,
          question: "Should the status page stay on our own servers?",
          options: [
            { label: "Keep self-hosted", recommended: true },
            { label: "Move to hosted DNS" },
          ],
          meanwhile: "Hold cutover plan until host choice lands.",
          task_id: waiting.task_id,
          wait: true,
        }),
      );
      const approval = toolRecord<{ key: string }>(
        await toolWrite(agent, "ask_approval", {
          space_id: space.id,
          task_id: waiting.task_id,
          to: deciderId,
          action: "Move the status page DNS record",
          values: [{ name: "Target", value: "status.example.net" }],
          meanwhile: "TTL is lowered to 60s ahead of cutover.",
        }),
      );
      return [
        { ...waiting, questionKey: question.key, approvalKey: approval.key },
        await start("Review the vendor contract"),
        await start("Rebuild the search index"),
      ] as const;
    });

  await test.step("the person previews and confirms abandoned work", async () => {
    cliRecord<TaskRecord>(
      await session.cli.run("task", "show", done.key, "--space", space.slug),
    );
    const abandoned = await start("Outdated research");
    const lease = target.facts.taskClaimLeaseMs ?? 1_800_000;
    test.setTimeout(lease + 120_000);
    await expect
      .poll(
        async () => {
          const task = cliRecord<{ claim: { lapsed: boolean } }>(
            await session.cli.run(
              "task",
              "show",
              abandoned.key,
              "--space",
              space.slug,
            ),
          );
          return task.claim.lapsed;
        },
        { timeout: lease + 30_000 },
      )
      .toBe(true);
    const path = `v1/namespaces/${org.slug}/spaces/${space.id}/tasks/${abandoned.key}/cancel`;
    const response = await asPerson(discovery, session, path, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ reason: "The research is no longer needed" }),
    });
    expect(response.status).toBe(422);
    const preview = (await response.json()) as {
      readonly preview: readonly string[];
    };
    expect(preview.preview[0]).toContain("cannot stop its agent");
    const unconfirmed = await session.cli.run(
      "task",
      "cancel",
      abandoned.key,
      "--space",
      space.slug,
      "--reason",
      "The research is no longer needed",
    );
    expect(unconfirmed.problem?.code).toBe("cli.cancelled");
    const closed = cliRecord<TaskRecord>(
      await session.cli.run(
        "task",
        "cancel",
        abandoned.key,
        "--space",
        space.slug,
        "--reason",
        "The research is no longer needed",
        "--yes",
      ),
    );
    expect(closed.state).toBe("canceled");
    expect(closed.state_reason).toBe("The research is no longer needed");
  });
  await test.step("the person tells them apart", async () => {
    const show = async (key: string) =>
      cliRecord<TaskRecord>(
        await session.cli.run("task", "show", key, "--space", space.slug),
      );
    const doneTask = await show(done.key);
    expect(doneTask.state).toBe("done");
    expect(doneTask.result).toEqual(done.result);
    const failedTask = await show(failed.key);
    expect(failedTask.state).toBe("failed");
    expect(failedTask.state_reason).toContain(failed.reason);
    expect(failedTask.failure).toEqual({
      reason: failed.reason,
      source: "agent",
      tried: failed.tried,
      needs: failed.needs,
      next: failed.next,
    });
    const canceledTask = await show(canceled.key);
    expect(canceledTask.state).toBe("canceled");
    expect(canceledTask.cancel_reason).toEqual({
      code: "not_needed",
      words: canceled.reason,
      of: null,
    });
    expect(canceledTask.side_effects).toBe(canceled.sideEffects);
  });

  const taskPage = new TaskPage(session.page, org.web ?? discovery.bases.web);
  if (!test.needs("surface.space_pages")) {
    await test.step("the unreleased task page shows the link notice", async () => {
      await taskPage.open(org.slug, space.slug, waiting.key);
      await expectLinkNotice(session.page);
    });
    return;
  }

  await test.step("the person reads why the agent failed its task on its page", async () => {
    await taskPage.open(org.slug, space.slug, failed.key);
    await taskPage.expectState("Failed");
    await taskPage.expectText(failed.reason);
    await taskPage.expectText(failed.tried);
    await taskPage.expectText(failed.needs);
    await taskPage.expectText(failed.next);
  });

  await test.step("the person reads why the agent canceled its task on its page", async () => {
    await taskPage.open(org.slug, space.slug, canceled.key);
    await taskPage.expectState("Canceled");
    await taskPage.expectText(canceled.reason);
    await taskPage.expectText(canceled.sideEffects);
  });

  await test.step("both quiet tasks' claims lapsed during the same wait", async () => {
    for (const { key } of [lapsed, resumed]) {
      const { claim } = cliRecord<{ claim: { lapsed: boolean } }>(
        await session.cli.run("task", "show", key, "--space", space.slug),
      );
      expect(claim.lapsed).toBe(true);
    }
  });

  await test.step("the person dismisses a cancel preview, then previews and confirms a lapsed task from its page", async () => {
    const reason = "The vendor dropped out";
    await taskPage.open(org.slug, space.slug, lapsed.key);
    await taskPage.expectState("Working");
    let dialog = await taskPage.openCancel("Review the vendor contract");
    await expect(taskPage.blockedCancel(dialog)).toBeDisabled();
    await taskPage.cancelReason(dialog).fill(reason);
    await taskPage.previewCancel(dialog, lapsed.key);
    await taskPage.dismissCancel(dialog);
    const kept = toolRecord<TaskRecord>(
      await agent.call("get_task", { task_id: lapsed.task_id }),
    );
    expect(kept.state).toBe("working");
    dialog = await taskPage.openCancel("Review the vendor contract");
    await taskPage.cancelReason(dialog).fill(reason);
    await taskPage.previewCancel(dialog, lapsed.key);
    await taskPage.confirmCancel(dialog);
    await taskPage.expectState("Canceled");
    await taskPage.expectText(reason);
    const task = toolRecord<TaskRecord>(
      await agent.call("get_task", { task_id: lapsed.task_id }),
    );
    expect(task.state).toBe("canceled");
    expect(task.state_reason).toBe(reason);
  });

  await test.step("a confirm is refused, keeps the reason and ends the offer when the agent came back after the preview", async () => {
    const reason = "No longer needed";
    await taskPage.open(org.slug, space.slug, resumed.key);
    const dialog = await taskPage.openCancel("Rebuild the search index");
    await taskPage.cancelReason(dialog).fill(reason);
    await taskPage.previewCancel(dialog, resumed.key);
    toolRecord(
      await toolWrite(agent, "add_checkpoint", {
        task_id: resumed.task_id,
        headline: "Indexed the first half",
      }),
    );
    await taskPage.confirmCancel(dialog);
    await expect(dialog.getByRole("alert")).toContainText(
      `${resumed.key} isn’t abandoned, so only its agent ends it.`,
    );
    await expect(taskPage.cancelReason(dialog)).toHaveValue(reason);
    await taskPage.leaveRefusedCancel(dialog);
    await taskPage.expectState("Working");
    await taskPage.expectNoCancel("Rebuild the search index");
  });

  await test.step("the decider answers in the Inbox", async () => {
    if (!test.needs("surface.inbox")) return;
    const inbox = new InboxPage(session.page, org.web ?? discovery.bases.web);
    const inboxTask = await start("Inbox decisions");
    const ask = (question: string, labels: readonly string[]) =>
      toolWrite(agent, "ask_question", {
        space_id: space.id,
        task_id: inboxTask.task_id,
        to: deciderId,
        question,
        options: labels.map((label) => ({ label })),
      });
    const askApproval = (action: string) =>
      toolWrite(agent, "ask_approval", {
        space_id: space.id,
        task_id: inboxTask.task_id,
        to: deciderId,
        action,
        values: [{ name: "Target", value: "status.example.net" }],
      });
    const row = (text: string) =>
      session.page.locator("[data-queue-row]").filter({ hasText: text });

    const writtenQuestion = "How should the status page announce the cutover?";
    await ask(writtenQuestion, ["Show the banner", "Keep quiet"]);
    await inbox.open(org.slug);
    await inbox.select(writtenQuestion);
    const writtenAnswer = "Show a short banner on the status page.";
    await inbox.answer(writtenAnswer);
    await expect(row(writtenQuestion)).toBeHidden();
    await inbox.expectInAll("Inbox decisions", `Answered · ${writtenAnswer}`);

    const pickQuestion = "Which status page host should stay live?";
    await ask(pickQuestion, ["Keep self-hosted", "Move to hosted DNS"]);
    await inbox.open(org.slug);
    await inbox.select(pickQuestion);
    await inbox.pick("Move to hosted DNS");
    await expect(
      session.page.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
    await inbox.undo();
    await inbox.pick("Keep self-hosted");
    await expect(
      session.page.getByRole("button", { name: "Undo", exact: true }),
    ).toBeVisible();
    await session.page.waitForTimeout(11_000);
    await session.page.reload();
    await expect(
      session.page.getByRole("heading", {
        level: 1,
        name: "Inbox",
        exact: true,
      }),
    ).toBeVisible();
    await expect(row(pickQuestion)).toBeHidden();
    await inbox.expectInAll("Inbox decisions", "Answered · Keep self-hosted");

    const approved = "Publish the status page DNS change";
    await askApproval(approved);
    await inbox.open(org.slug);
    await inbox.select(approved);
    await inbox.decide("Approve");
    await expect(row(approved)).toBeHidden();
    await inbox.expectInAll("Inbox decisions", "Approved");

    const declined = "Restart the status page service";
    await askApproval(declined);
    await inbox.open(org.slug);
    await inbox.select(declined);
    await inbox.decide("Decline…");
    await inbox.decide("Decline approval");
    await expect(row(declined)).toBeHidden();
    await inbox.expectInAll("Inbox decisions", "Declined");

    const cliQuestion = "Who should approve the cutover banner?";
    const cliResponse = toolRecord<{ key: string }>(
      await ask(cliQuestion, ["The owner", "The agent"]),
    );
    await inbox.open(org.slug);
    await inbox.select(cliQuestion);
    const cliAnswer = "The owner approves the banner.";
    cliRecord(
      await session.cli.run(
        "request",
        "answer",
        cliResponse.key,
        cliAnswer,
        "--space",
        space.slug,
      ),
    );
    await inbox.pick("The owner");
    await expect(session.page.getByRole("alert").first()).toContainText(
      /This decision changed|Nothing new was recorded/u,
    );
    await session.page.reload();
    await expect(
      session.page.getByRole("heading", {
        level: 1,
        name: "Inbox",
        exact: true,
      }),
    ).toBeVisible();
    await expect(row(cliQuestion)).toBeHidden();
    await inbox.expectInAll("Inbox decisions", `Answered · ${cliAnswer}`);
  });

  await test.step("old list and task addresses redirect after space rename and show both holds in panel and page", async () => {
    const newSlug = `${space.slug}-renamed`;
    const headers = {
      "content-type": "application/json",
      "idempotency-key": newIdempotencyKey(),
    };
    const path = `v1/namespaces/${org.slug}/spaces/${space.id}`;
    const body = JSON.stringify({ slug: newSlug });
    const renamed = await asPerson(discovery, session, path, {
      method: "PATCH",
      headers,
      body,
    });
    expect(renamed.status).toBe(200);
    const list = (s: string) => `${org.slug}/${s}/tasks?own=1&state=waiting`;
    await taskPage.openAt(list(space.slug), list(newSlug));
    const panel = await taskPage.openPanel(waiting.key, waitingTitle);
    await taskPage.expectWaitingHolds(waiting, panel);
    await taskPage.closePanel(panel, list(newSlug));
    const taskPath = (s: string) => `${org.slug}/${s}/tasks/${waiting.key}`;
    await taskPage.openAt(taskPath(space.slug), taskPath(newSlug));
    await taskPage.expectTitle(waitingTitle);
    await taskPage.expectWaitingHolds(waiting);

    await test.step("a space viewer sees waiting request details without interactive controls", async () => {
      const viewerSession = await signIn(org, viewer);
      const viewerTasks = new TaskPage(
        viewerSession.page,
        org.web ?? discovery.bases.web,
      );
      await viewerTasks.open(org.slug, newSlug, waiting.key);
      await viewerTasks.expectTitle(waitingTitle);
      await viewerTasks.expectReadOnlyWaiting(
        "Should the status page stay on our own servers?",
      );
      await expect(viewerTasks.waitingCard()).toContainText("Keep self-hosted");
      await expect(
        viewerTasks
          .waitingCard()
          .getByRole("button", { name: /^Keep self-hosted/u }),
      ).toHaveCount(0);
      await viewerSession.page.close();
    });

    await test.step("the decider pages holds, undoes a reloaded hold, answers in own words, and settles approvals", async () => {
      await taskPage.expectWaitingPager(1, 2);
      await expect(taskPage.waitingCard()).toContainText(
        "Should the status page stay on our own servers?",
      );
      await taskPage.pageWaitingRequest("next");
      await taskPage.expectWaitingPager(2, 2);
      await expect(taskPage.waitingCard()).toContainText(
        "Move the status page DNS record",
      );
      await expect(taskPage.waitingCard()).toContainText("status.example.net");
      await expect(taskPage.waitingCard()).toContainText(
        "TTL is lowered to 60s ahead of cutover.",
      );
      await taskPage.pageWaitingRequest("previous");
      await taskPage.expectWaitingPager(1, 2);

      await taskPage.holdQuestionOption("Keep self-hosted");
      await session.page.reload();
      await expect(
        taskPage.waitingCard().getByText(/Answered Keep self-hosted/u),
      ).toBeVisible();
      await expect(
        taskPage
          .waitingCard()
          .getByRole("button", { name: "Undo", exact: true }),
      ).toBeVisible();
      await taskPage.undoHeldQuestion("Keep self-hosted");

      await taskPage.answerQuestionOwnWords(
        "Keep status page self-hosted for Q1 and review DNS after launch.",
      );
      await expect(taskPage.waitingCard()).toContainText(
        "Move the status page DNS record",
      );
      await taskPage.expectState("Waiting");
      await expect(
        taskPage.waitingCard().getByText("1 of 2", { exact: true }),
      ).toHaveCount(0);

      await taskPage.declineWaitingRequest(
        "Hold DNS migration until after Q1 freezes lift.",
      );
      await taskPage.expectState("Working");
      await expect(taskPage.waitingCard()).toHaveCount(0);

      const conflictApproval = toolRecord<{ key: string }>(
        await toolWrite(agent, "ask_approval", {
          space_id: space.id,
          task_id: waiting.task_id,
          to: deciderId,
          action: "Publish status DNS CNAME change",
          values: [
            {
              name: "Record",
              value: "status.example.net -> ingress.example.net",
            },
          ],
        }),
      );
      await session.page.reload();
      await expect(taskPage.waitingCard()).toContainText(
        "Publish status DNS CNAME change",
      );
      cliRecord(
        await session.cli.run(
          "request",
          "decline",
          conflictApproval.key,
          "--reason",
          "Superseded from CLI",
          "--space",
          newSlug,
        ),
      );
      await taskPage.approveWaitingRequest();
      await taskPage.expectState("Working");
      await taskPage.expectDecisionConflict(
        /Nothing new was recorded\..*was already declined/u,
      );

      await toolWrite(agent, "ask_approval", {
        space_id: space.id,
        task_id: waiting.task_id,
        to: deciderId,
        action: "Enable TLS strict redirect on status host",
        values: [{ name: "Mode", value: "Strict HTTPS" }],
      });
      await session.page.reload();
      await expect(taskPage.waitingCard()).toContainText(
        "Enable TLS strict redirect on status host",
      );
      await taskPage.approveWaitingRequest();
      await taskPage.expectState("Working");
      await expect(taskPage.waitingCard()).toHaveCount(0);

      if (test.needs("surface.focused_view")) {
        await test.step("the request address redirects to the task drawer and resolves multi-hold waits alongside task facts", async () => {
          const web = org.web ?? discovery.bases.web;
          const focused = new FocusedRequestPage(session.page, web);
          const qFocused = toolRecord<{ key: string }>(
            await toolWrite(agent, "ask_question", {
              space_id: space.id,
              task_id: waiting.task_id,
              to: deciderId,
              question: "Which fallback banner should appear during cutover?",
              options: [
                { label: "Read-only banner", recommended: true },
                { label: "Maintenance notice" },
              ],
              wait: true,
            }),
          );
          const aFocused = toolRecord<{ key: string }>(
            await toolWrite(agent, "ask_approval", {
              space_id: space.id,
              task_id: waiting.task_id,
              to: deciderId,
              action: "Cut over external status page CNAME",
              values: [{ name: "TTL", value: "60s" }],
            }),
          );

          await taskPage.open(org.slug, newSlug, waiting.key);
          const waitFactLink = session.page.getByRole("link", {
            name: /^you\b/u,
          });
          await waitFactLink.click();
          await focused.expectRedirectToTaskRequest(
            org.slug,
            newSlug,
            waiting.key,
            aFocused.key,
          );
          await expect(focused.drawer()).toContainText(
            "Cut over external status page CNAME",
          );
          await focused.pressEscapeToCloseDrawer();
          await expect(session.page).not.toHaveURL(/[?&]request=/u);

          const viewerSession = await signIn(org, viewer);
          const viewerFocused = new FocusedRequestPage(viewerSession.page, web);
          await viewerFocused.openSpaceRequest(org.slug, newSlug, aFocused.key);
          await viewerFocused.expectRedirectToTaskRequest(
            org.slug,
            newSlug,
            waiting.key,
            aFocused.key,
          );
          await viewerFocused.expectReadOnly(
            "Cut over external status page CNAME",
            true,
          );
          await viewerSession.page.close();

          await focused.openSpaceRequest(org.slug, newSlug, qFocused.key);
          await focused.expectRedirectToTaskRequest(
            org.slug,
            newSlug,
            waiting.key,
            qFocused.key,
          );
          await focused.holdQuestionOption("Read-only banner", true);
          await session.page.reload();
          await expect(focused.drawer()).toBeVisible();
          await expect(
            focused.drawer().getByRole("button", { name: "Undo", exact: true }),
          ).toBeVisible();
          await focused.undoHeldQuestion(true);
          await focused.answerInOwnWords(
            "Show a concise read-only status banner during cutover.",
            true,
          );
          await focused.closeDrawer();
          await taskPage.expectState("Waiting");

          await focused.openSpaceRequest(org.slug, newSlug, aFocused.key);
          await focused.expectRedirectToTaskRequest(
            org.slug,
            newSlug,
            waiting.key,
            aFocused.key,
          );
          await focused.approve(true);
          await focused.closeDrawer();
          await taskPage.expectState("Working");
          await expect(taskPage.waitingCard()).toHaveCount(0);
        });
      }
    });
  });
});
