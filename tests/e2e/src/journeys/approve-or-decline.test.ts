import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliRecord,
  cliRefusal,
  createEntry,
  expectInboxUnreleased,
  inboxAddress,
  joinSpace,
  needsWithRefusals,
  onlyProposal,
  personAt,
  proposeEntryChange,
  showEntry,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
  type RequestRecord,
  type TaskRecord,
} from "../flows";

import { InboxPage, revealAndClick } from "../pages/inbox";
import { expectLinkNotice } from "../pages/notices";
import { KnowledgePage } from "../pages/knowledge";
import { FocusedRequestPage } from "../pages/request";
import { TaskPage } from "../pages/tasks";

test("core/spaces/knowledge: Approve or decline an agent's change before it applies", async ({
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
  const observer = personAt(org, 1);
  const session = await signIn(org, person);
  const space = await spaceWith(session, `Approvals ${person.username}`, [
    [observer, "viewer"],
  ]);
  const original = "# Release\n\n1. Tag the commit.";
  const approved = "# Release\n\n1. Tag the commit.\n2. Announce it.";
  const entry = await createEntry(
    session,
    space,
    "release/checklist.md",
    "Release steps",
    original,
  );
  expect(entry.version).toBe(1);
  const agent = await connect(org, person, "Releaser");
  await joinSpace(session, agent, space, "Releaser");
  const readProposal = async (request: RequestRecord) =>
    onlyProposal(
      cliRecord<RequestRecord>(
        await session.cli.run(
          "request",
          "show",
          request.key,
          "--space",
          space.slug,
        ),
      ),
    );

  const { task_id, request } =
    await test.step("the agent's change waits for the person", async () => {
      const { task_id } = toolRecord<{ task_id: string }>(
        await toolWrite(agent, "start_task", {
          space_id: space.id,
          title: "Cut the release",
        }),
      );
      const request = await proposeEntryChange(
        agent,
        task_id,
        entry.id,
        entry.version,
        approved,
      );
      expect(await showEntry(session, space, entry.key)).toMatchObject({
        version: 1,
        content: original,
      });
      expect(
        toolRecord<TaskRecord>(await agent.call("get_task", { task_id })).state,
      ).toBe("working");
      return { task_id, request };
    });

  await test.step("an approval applies it", async () => {
    const proposal = await readProposal(request);
    cliRecord(
      await session.cli.run(
        "knowledge",
        "approve",
        proposal.id,
        "--hash",
        proposal.hash,
        "--space",
        space.slug,
      ),
    );
    expect(await showEntry(session, space, entry.key)).toMatchObject({
      version: 2,
      content: approved,
    });
  });

  await test.step("a decline leaves the entry as it was", async () => {
    const request = await proposeEntryChange(
      agent,
      task_id,
      entry.id,
      (await showEntry(session, space, entry.key)).version,
      "# Release\n\nShip it.",
    );
    const proposal = await readProposal(request);
    cliRecord(
      await session.cli.run(
        "knowledge",
        "decline",
        proposal.id,
        "--reason",
        "not_needed",
        "--text",
        "Keep the steps",
        "--hash",
        proposal.hash,
        "--space",
        space.slug,
      ),
    );
    expect(await showEntry(session, space, entry.key)).toMatchObject({
      version: 2,
      content: approved,
    });
  });

  if (test.needs("surface.space_pages")) {
    await test.step("a lead edits a proposed change on the web, approves it, and the entry names them", async () => {
      const rollback = await createEntry(
        session,
        space,
        "release/rollback.md",
        "Rollback steps",
        "# Rollback\n\n1. Revert the tag.",
      );
      await proposeEntryChange(
        agent,
        task_id,
        rollback.id,
        rollback.version,
        "# Rollback\n\n1. Delete the tag.",
      );
      const edited = "# Rollback\n\n1. Delete the tag.\n2. Tell the team.";
      const knowledge = new KnowledgePage(
        session.page,
        org.web ?? discovery.bases.web,
      );
      await knowledge.openReview(org.slug, space.slug);
      await knowledge.openReviewRow("Rollback.md");
      await session.page
        .getByRole("button", { name: "More for this change", exact: true })
        .click();
      await session.page
        .getByRole("menuitem", { name: "Edit first", exact: true })
        .click();
      await knowledge.switchToMarkdown();
      await knowledge.write().fill(edited);
      await session.page
        .getByRole("button", { name: "Review my edits", exact: true })
        .click();
      await revealAndClick(session.page, "Approve");
      await expect
        .poll(
          async () => (await showEntry(session, space, rollback.key)).content,
        )
        .toBe(edited);
      await session.page.goto(
        knowledge.address(org.slug, space.slug, "release", "rollback.md").href,
      );
      await expect(
        session.page
          .getByText(
            `Edited by \u2068${person.username}\u2069 before approving`,
          )
          .first(),
      ).toBeVisible();
    });
  }

  await test.step("an action Approval holds work, while a Knowledge proposal leaves it Working", async () => {
    const spaces = toolRecord<{
      items: readonly { caller_person_id: string }[];
    }>(await agent.call("list_spaces", {}));
    const task = toolRecord<TaskRecord>(
      await toolWrite(agent, "start_task", {
        space_id: space.id,
        title: "Confirm the release",
      }),
    );
    const approval = toolRecord<{ id: string; key: string }>(
      await toolWrite(agent, "ask_approval", {
        space_id: space.id,
        task_id: task.task_id,
        to: spaces.items[0]?.caller_person_id,
        action: "Publish the release",
        values: [{ name: "Version", value: "1" }],
      }),
    );
    const read = async () =>
      toolRecord<TaskRecord>(
        await agent.call("get_task", { task_id: task.task_id }),
      );
    expect(await read()).toMatchObject({
      state: "waiting",
      waiting_requests: [{ id: approval.id, kind: "approval" }],
    });
    // Only the person's click in their browser approves an Approval.
    const web = org.web ?? discovery.bases.web;
    if (test.needs("surface.space_pages")) {
      const taskPage = new TaskPage(session.page, web);
      await taskPage.open(org.slug, space.slug, task.key);
      await taskPage.approveWaitingRequest();
    } else {
      const address = inboxAddress(web, org.slug);
      address.searchParams.set("request", approval.id);
      await session.page.goto(address.href);
      await new InboxPage(session.page, web).decide("Approve");
    }
    await expect
      .poll(read)
      .toMatchObject({ state: "working", waiting_requests: [] });
    const longChecklist = [
      "# Release",
      "",
      "Confirm before publishing.",
      "",
      ...Array.from(
        { length: 60 },
        (_, index) =>
          `${String(index + 1)}. Verify release check ${String(index + 1)} passes before announcing the build.`,
      ),
    ].join("\n");
    const proposed = await proposeEntryChange(
      agent,
      task.task_id,
      entry.id,
      (await showEntry(session, space, entry.key)).version,
      longChecklist,
    );
    expect(await read()).toMatchObject({
      state: "working",
      waiting_requests: [],
    });

    const knowledge = new KnowledgePage(
      session.page,
      org.web ?? discovery.bases.web,
    );
    const hasPages = test.needs("surface.space_pages");
    const hasFocused = test.needs("surface.focused_view");
    if (hasPages && hasFocused) {
      await test.step("a lead approves from Review and declines from the request address", async () => {
        await knowledge.openReview(org.slug, space.slug);
        await knowledge.openReviewRow("Checklist.md");
        await revealAndClick(session.page, "Approve");
        await expect(session.page.getByText(/Approved by/i)).toBeVisible();
        await expect
          .poll(
            async () => (await showEntry(session, space, entry.key)).version,
          )
          .toBe(3);

        const toDecline = await proposeEntryChange(
          agent,
          task.task_id,
          entry.id,
          3,
          "# Release\n\nSkip checks.",
        );
        const requestUrl = knowledge.requestAddress(
          org.slug,
          space.slug,
          toDecline.key,
        ).href;
        await session.page.goto(requestUrl);
        await expect(session.page).toHaveURL(
          new RegExp(
            `/knowledge/release/checklist\\.md\\?request=${toDecline.key}$`,
          ),
        );
        await knowledge.declineWithReason("Not true");
        await expect(session.page.getByText(/Declined by/i)).toBeVisible();
        await expect(session.page.getByText(/Not true/)).toBeVisible();

        await session.page.goto(requestUrl);
        await expect(
          session.page.getByText(/Declined by/i).filter({ visible: true }),
        ).toBeVisible();
        await expect(
          session.page.getByText(/Not true/).filter({ visible: true }),
        ).toBeVisible();
        expect(await showEntry(session, space, entry.key)).toMatchObject({
          version: 3,
          content: longChecklist,
        });
      });

      await test.step("standalone space requests resolve to their canonical request address and refuse a non-decider", async () => {
        const focused = new FocusedRequestPage(
          session.page,
          org.web ?? discovery.bases.web,
        );
        const beside = test.needs("surface.overview");
        const opensAt = (key: string) =>
          beside
            ? focused.overviewRequestAddress(org.slug, space.slug, key).href
            : focused.requestAddress(org.slug, space.slug, key).href;
        const standaloneQuestion = toolRecord<{ id: string; key: string }>(
          await toolWrite(agent, "ask_question", {
            space_id: space.id,
            to: spaces.items[0]?.caller_person_id,
            question: "Should Releaser archive older release notes?",
            options: [
              { label: "Archive old notes", recommended: true },
              { label: "Keep in folder" },
            ],
            wait: false,
          }),
        );
        const standaloneApproval = toolRecord<{ id: string; key: string }>(
          await toolWrite(agent, "ask_approval", {
            space_id: space.id,
            to: spaces.items[0]?.caller_person_id,
            action: "Publish v3.2 release notes publicly",
            values: [{ name: "Target", value: "Docs portal" }],
          }),
        );

        const observerSession = await signIn(org, observer);
        const observerView = new FocusedRequestPage(
          observerSession.page,
          org.web ?? discovery.bases.web,
        );
        await observerView.openSpaceRequest(
          org.slug,
          space.slug,
          standaloneApproval.key,
        );
        if (beside) {
          await observerView.expectReadOnly(
            "Publish v3.2 release notes publicly",
          );
        }
        cliRefusal(
          await observerSession.cli.run(
            "request",
            "approve",
            standaloneApproval.key,
            "--space",
            space.slug,
          ),
        );
        await observerSession.page.close();

        await focused.openSpaceRequest(
          org.slug,
          space.slug,
          standaloneQuestion.id,
        );
        await expect(session.page).toHaveURL(opensAt(standaloneQuestion.key));
        const currentSection = session.page
          .locator('a[aria-current="page"]')
          .filter({ hasText: /^(Overview|Goals|Tasks|Knowledge)$/u });
        if (beside) {
          await expect(currentSection.first()).toHaveText("Overview");
        } else {
          await expect(currentSection).toHaveCount(0);
        }

        await session.page.goto(
          focused.namespaceRequestAddress(org.slug, standaloneApproval.id).href,
        );
        await expect(session.page).toHaveURL(opensAt(standaloneApproval.key));

        const missingSpaceReq = await session.page.goto(
          focused.requestAddress(org.slug, space.slug, "R-99999").href,
        );
        expect(missingSpaceReq?.status()).toBe(404);
        for (const search of [
          "?request=R-99999",
          "?request=not-a-request",
          "?request=",
          "?request=R-1&request=R-2",
        ]) {
          const address = focused.overviewRequestAddress(
            org.slug,
            space.slug,
            "",
          );
          address.search = search;
          const missing = await session.page.goto(address.href);
          expect(missing?.status()).toBe(404);
        }
        const invalidNamespaceReq = await session.page.goto(
          focused.namespaceRequestAddress(org.slug, "not-a-request").href,
        );
        expect(invalidNamespaceReq?.status()).toBe(404);
      });
    } else if (!hasPages) {
      await test.step("unreleased Knowledge shows the link notice", async () => {
        await session.page.goto(
          knowledge.reviewAddress(org.slug, space.slug).href,
        );
        await expectLinkNotice(session.page);
      });
    } else {
      await test.step("without the focused view, a request's address opens the Inbox", async () => {
        await session.page.goto(
          knowledge.requestAddress(org.slug, space.slug, proposed.key).href,
        );
        if (test.needs("surface.inbox")) {
          const web = org.web ?? discovery.bases.web;
          const inbox = inboxAddress(web, org.slug);
          inbox.searchParams.set("request", proposed.id);
          await expect(session.page).toHaveURL(inbox.href);
        } else await expectLinkNotice(session.page);
      });
    }
  });

  await test.step("a reviewer approves one proposal and declines another in the Inbox pane, and All shows both resolved", async () => {
    const web = org.web ?? discovery.bases.web;
    if (!test.needs("surface.inbox")) {
      await expectInboxUnreleased(session.page, web, org.slug);
      return;
    }
    const notes = await createEntry(
      session,
      space,
      "release/notes.md",
      "Release notes",
      "# Notes\n\nDraft the summary.",
    );
    const current = await showEntry(session, space, entry.key);
    await proposeEntryChange(
      agent,
      task_id,
      entry.id,
      current.version,
      "# Release\n\nTag, announce, and archive.",
    );
    const notesTask = toolRecord<{ task_id: string }>(
      await toolWrite(agent, "start_task", {
        space_id: space.id,
        title: "Prepare the release notes",
      }),
    ).task_id;
    const notesCurrent = await showEntry(session, space, notes.key);
    await proposeEntryChange(
      agent,
      notesTask,
      notes.id,
      notesCurrent.version,
      "# Notes\n\nPublish the customer summary.",
    );
    const inbox = new InboxPage(session.page, web);
    await inbox.open(org.slug);
    await inbox.select("Checklist.md");
    await inbox.revealAndDecide("Approve");
    await expect(
      session.page
        .locator("[data-queue-row]")
        .filter({ hasText: "Checklist.md" }),
    ).toBeHidden();
    await inbox.select("Notes.md");
    await inbox.decide("Decline");
    await inbox.decide("Not true");
    await inbox.decide("Decline");
    await expect(
      session.page.locator("[data-queue-row]").filter({ hasText: "Notes.md" }),
    ).toBeHidden();
    await inbox.expectInAll("Checklist.md", "Approved");
    await inbox.expectInAll("Notes.md", "Declined");
    expect(await showEntry(session, space, entry.key)).toMatchObject({
      version: current.version + 1,
      content: "# Release\n\nTag, announce, and archive.",
    });
    expect(await showEntry(session, space, notes.key)).toMatchObject({
      version: notesCurrent.version,
      content: notesCurrent.content,
    });
  });
});
