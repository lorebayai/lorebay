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
  toolRefusal,
  toolWrite,
  type TaskRecord,
} from "../flows";

test("core/spaces/tasks: Claim planned work without colliding", async ({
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
  const teammate = personAt(org, 1);
  const session = await signIn(org, owner);
  const teammateSession = await signIn(org, teammate);
  const space = await spaceWith(session, `Claims ${owner.username}`, [
    [teammate, "contributor"],
  ]);
  const planner = await connect(org, owner, "Planner");
  const worker = await connect(org, teammate, "Worker");
  await joinSpace(session, planner, space, "Planner");
  await joinSpace(teammateSession, worker, space, "Worker");

  const { task_id, key } =
    await test.step("an agent plans a task while it works", async () => {
      const parent = toolRecord<TaskRecord & { short_link: string | null }>(
        await toolWrite(planner, "start_task", {
          space_id: space.id,
          title: "Prepare the release",
        }),
      );
      const planned = toolRecord<{ task_id: string; key: string }>(
        await toolWrite(planner, "create_task", {
          space_id: space.id,
          title: "Write the release notes",
          parent: parent.task_id,
        }),
      );
      const read = toolRecord<TaskRecord>(
        await planner.call("get_task", { task_id: planned.task_id }),
      );
      expect(read.state).toBe("planned");
      expect(read.parent).toEqual({
        task_id: parent.task_id,
        key: parent.key,
        short_link: parent.short_link,
      });
      return planned;
    });

  await test.step("another party's agent finds and claims it", async () => {
    const { caller_person } = cliRecord<{ caller_person: string }>(
      await teammateSession.cli.run("space", "show", space.slug),
    );
    const planned = toolRecord<{ items: TaskRecord[] }>(
      await worker.call("list_tasks", { space_id: space.id, state: "planned" }),
    );
    expect(planned.items.map((task) => task.task_id)).toContain(task_id);
    expect(
      toolRecord<TaskRecord>(
        await toolWrite(worker, "claim_task", { task_id }),
      ),
    ).toMatchObject({
      state: "working",
      holder: "Worker",
      person: caller_person,
    });
  });

  await test.step("the planner's agent can't take it or write to it", async () => {
    toolRefusal(await toolWrite(planner, "claim_task", { task_id }));
    toolRefusal(
      await toolWrite(planner, "add_checkpoint", {
        task_id,
        headline: "Drafted",
      }),
    );
    toolRecord(
      await toolWrite(worker, "add_checkpoint", {
        task_id,
        headline: "Drafted the notes",
      }),
    );
  });

  await test.step("one holder and its work", async () => {
    expect(
      toolRecord<TaskRecord>(await worker.call("get_task", { task_id })).holder,
    ).toBe("Worker");
    const outline = cliItems<{ agent: { name: string }; headline: string }>(
      await session.cli.run("task", "history", key, "--space", space.slug),
    );
    expect(
      outline.map(({ agent, headline }) => [agent.name, headline]),
    ).toEqual([[`${teammate.username}'s Worker`, "Drafted the notes"]]);
  });
});
