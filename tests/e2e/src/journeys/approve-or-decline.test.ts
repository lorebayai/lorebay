import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliRecord,
  cliRefusal,
  createEntry,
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

import { InboxPage } from "../pages/inbox";
import { expectLinkNotice } from "../pages/notices";
import { KnowledgePage } from "../pages/knowledge";
import { FocusedRequestPage } from "../pages/request";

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
    cliRecord(
      await session.cli.run(
        "request",
        "approve",
        approval.key,
        "--space",
        space.slug,
      ),
    );
    expect(await read()).toMatchObject({
      state: "working",
      waiting_requests: [],
    });
    const proposed = await proposeEntryChange(
      agent,
      task.task_id,
      entry.id,
      (await showEntry(session, space, entry.key)).version,
      "# Release\n\nConfirm before publishing.",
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
        await session.page
          .getByRole("button", { name: "Approve", exact: true })
          .click();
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
        await expect(session.page.getByText(/Declined by/i)).toBeVisible();
        await expect(session.page.getByText(/Not true/)).toBeVisible();
        expect(await showEntry(session, space, entry.key)).toMatchObject({
          version: 3,
          content: "# Release\n\nConfirm before publishing.",
        });
      });

      await test.step("standalone space requests render at the request address and respect access controls", async () => {
        const focused = new FocusedRequestPage(
          session.page,
          org.web ?? discovery.bases.web,
        );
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
        const secondApproval = toolRecord<{ id: string; key: string }>(
          await toolWrite(agent, "ask_approval", {
            space_id: space.id,
            to: spaces.items[0]?.caller_person_id,
            action: "Announce release in changelog feed",
            values: [{ name: "Channel", value: "Changelog" }],
          }),
        );
        const reasonlessApproval = toolRecord<{ id: string; key: string }>(
          await toolWrite(agent, "ask_approval", {
            space_id: space.id,
            to: spaces.items[0]?.caller_person_id,
            action: "Update release tag index",
            values: [{ name: "Tag", value: "v3.2.0" }],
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
        await observerView.expectReadOnly(
          "Publish v3.2 release notes publicly",
          false,
        );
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
        await expect(session.page).toHaveURL(
          focused.requestAddress(org.slug, space.slug, standaloneQuestion.key)
            .href,
        );
        await expect(
          session.page
            .locator('a[aria-current="page"]')
            .filter({ hasText: /^(Overview|Goals|Tasks|Knowledge)$/u }),
        ).toHaveCount(0);
        await focused.holdQuestionOption("Archive old notes", false);
        await session.page.reload();
        await expect(
          session.page.getByRole("button", { name: "Undo", exact: true }),
        ).toBeVisible();
        await focused.undoHeldQuestion(false);
        await focused.answerInOwnWords(
          "Archive notes older than two quarters after tagging.",
          false,
        );
        await session.page.reload();
        await expect(
          session.page.getByText(
            "Archive notes older than two quarters after tagging.",
          ),
        ).toBeVisible();

        await session.page.goto(
          focused.namespaceRequestAddress(org.slug, standaloneApproval.id).href,
        );
        await expect(session.page).toHaveURL(
          focused.requestAddress(org.slug, space.slug, standaloneApproval.key)
            .href,
        );
        await focused.approve(false);
        await session.page.reload();
        await expect(session.page.getByText(/Approved/i)).toBeVisible();

        await focused.openSpaceRequest(
          org.slug,
          space.slug,
          secondApproval.key,
        );
        await focused.decline("Wait for partner sign-off first.", false);
        await session.page.reload();
        await expect(session.page.getByText(/Declined/i)).toBeVisible();
        await expect(
          session.page.getByText("Wait for partner sign-off first."),
        ).toBeVisible();

        await focused.openSpaceRequest(
          org.slug,
          space.slug,
          reasonlessApproval.key,
        );
        await focused.decline("", false);
        await session.page.reload();
        await expect(session.page.getByText(/declined/iu)).toBeVisible();
        await expect(session.page.getByText(/“Declined”/u)).toHaveCount(0);

        const missingSpaceReq = await session.page.goto(
          focused.requestAddress(org.slug, space.slug, "R-99999").href,
        );
        expect(missingSpaceReq?.status()).toBe(404);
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
      await test.step("unreleased Request shows the link notice", async () => {
        await session.page.goto(
          knowledge.requestAddress(org.slug, space.slug, proposed.key).href,
        );
        await expectLinkNotice(session.page);
      });
    }
  });

  await test.step("the Inbox proposal link opens the Knowledge decision and All shows it resolved", async () => {
    if (!test.needs("surface.inbox")) return;
    const current = await showEntry(session, space, entry.key);
    const proposed = await proposeEntryChange(
      agent,
      task_id,
      entry.id,
      current.version,
      "# Release\n\nTag, announce, and archive.",
    );
    const web = org.web ?? discovery.bases.web;
    const inbox = new InboxPage(session.page, web);
    await inbox.open(org.slug);
    await inbox.select("Checklist.md");
    const pane = session.page.getByLabel("Selected record");
    await pane.getByRole("link", { name: /Checklist\.md/u }).click();
    await expect(session.page).toHaveURL(
      new RegExp(
        `/knowledge/release/checklist\\.md\\?request=${proposed.key}$`,
      ),
    );
    await session.page
      .getByRole("button", { name: "Approve", exact: true })
      .click();
    await expect(session.page.getByText(/Approved by/i)).toBeVisible();
    await inbox.open(org.slug);
    await inbox.expectInAll("Checklist.md", "Approved");
  });
});
