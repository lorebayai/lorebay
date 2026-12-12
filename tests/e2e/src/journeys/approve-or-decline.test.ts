import { expect, test } from "../fixtures";
import {
  cliRecord,
  onlyProposal,
  personAt,
  spaceWith,
  toolRecord,
  type EntryRecord,
  type RequestRecord,
  type TaskRecord,
} from "../flows";

test("core/spaces/requests: Approve or decline before an agent acts", async ({
  target,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(1);
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const space = await spaceWith(session, `Waiting ${person.username}`);
  const entry = cliRecord<EntryRecord>(
    await session.cli.run(
      "knowledge",
      "create",
      "release/checklist.md",
      "--space",
      space.slug,
      "--summary",
      "Release steps",
      "--content",
      "# Release\n\n1. Tag the commit.",
    ),
  );
  const agent = await connect(org, person, "Releaser");
  const { task_id } = toolRecord<{ task_id: string }>(
    await agent.call("create_task", {
      space_id: space.id,
      title: "Cut the release",
      planned: false,
    }),
  );
  const state = async () =>
    toolRecord<TaskRecord>(await agent.call("get_task", { task_id })).state;
  const ask = async (content: string) =>
    onlyProposal(
      toolRecord<RequestRecord>(
        await agent.call("create_request", {
          task_id,
          wait: true,
          action: "change",
          target_entry_id: entry.id,
          content,
        }),
      ),
    );

  await test.step("the agent waits with a reason and resumes", async () => {
    expect(
      toolRecord<TaskRecord>(
        await agent.call("update_task", {
          task_id,
          state: "waiting",
          state_reason: "Waiting for the build",
        }),
      ),
    ).toMatchObject({
      state: "waiting",
      state_reason: "Waiting for the build",
    });
    expect(
      toolRecord<TaskRecord>(
        await agent.call("update_task", { task_id, state: "working" }),
      ).state,
    ).toBe("working");
  });

  await test.step("the agent waits on an approval and resumes when the person approves", async () => {
    const approved = "# Release\n\n1. Tag the commit.\n2. Announce it.";
    const proposal = await ask(approved);
    expect(await state()).toBe("waiting");
    cliRecord(
      await session.cli.run(
        "request",
        "approve",
        proposal.id,
        "--revision",
        "1",
        "--space",
        space.slug,
      ),
    );
    expect(await state()).toBe("working");
    const read = cliRecord<EntryRecord>(
      await session.cli.run(
        "knowledge",
        "show",
        entry.key,
        "--space",
        space.slug,
      ),
    );
    expect(read.content).toBe(approved);
  });

  await test.step("the agent resumes when the person declines", async () => {
    const proposal = await ask("# Release\n\nShip it.");
    expect(await state()).toBe("waiting");
    cliRecord(
      await session.cli.run(
        "request",
        "reject",
        proposal.id,
        "--reason",
        "Keep the steps",
        "--revision",
        "1",
        "--space",
        space.slug,
      ),
    );
    expect(await state()).toBe("working");
  });
});
