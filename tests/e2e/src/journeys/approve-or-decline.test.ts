import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliRecord,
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

test("core/spaces/knowledge: Approve or decline an agent's change before it applies", async ({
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
  const space = await spaceWith(session, `Approvals ${person.username}`);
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
  // TODO(#660): Bind the decision to the version read and exercise the decline reason choices.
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
        await toolWrite(agent, "create_task", {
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
        "--revision",
        String(proposal.revision),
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
        "Keep the steps",
        "--revision",
        String(proposal.revision),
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
      await toolWrite(agent, "create_task", {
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
    await proposeEntryChange(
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
  });
});
