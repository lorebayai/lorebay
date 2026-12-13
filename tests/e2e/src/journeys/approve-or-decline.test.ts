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
        "request",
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
      "# Release\n\nShip it.",
    );
    const proposal = await readProposal(request);
    cliRecord(
      await session.cli.run(
        "request",
        "reject",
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

  // TODO(#657): Ask for an Approval the task waits on, and resume the task when the person decides.
  // The Approval holds the task Waiting, while a Knowledge proposal leaves it Working.
});
