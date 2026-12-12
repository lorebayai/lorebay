import { expect, test } from "../fixtures";
import {
  cliRecord,
  personAt,
  spaceWith,
  toolRecord,
  toolRefusal,
  type TaskRecord,
} from "../flows";

test("core/spaces/tasks: Claim planned work without colliding", async ({
  target,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(2);
  const owner = personAt(org, 0);
  const teammate = personAt(org, 1);
  const owners = await signIn(org, owner);
  const space = await spaceWith(owners, `Claims ${owner.username}`, [
    [teammate, "contributor"],
  ]);
  const planner = await connect(org, owner, "Planner");
  const worker = await connect(org, teammate, "Worker");

  const byPerson = await test.step("plans a task on the CLI", async () =>
    cliRecord<{ task_id: string }>(
      await owners.cli.run(
        "task",
        "plan",
        "--title",
        "Write the release notes",
        "--space",
        space.slug,
      ),
    ));
  const byAgent = await test.step("plans a task through an agent", async () =>
    toolRecord<{ task_id: string }>(
      await planner.call("create_task", {
        space_id: space.id,
        title: "Update the changelog",
        planned: true,
      }),
    ));

  await test.step("another party's agent lists both and claims them", async () => {
    const claimable = toolRecord<{ data: TaskRecord[] }>(
      await worker.call("list_tasks", { space_id: space.id, claimable: true }),
    );
    expect(claimable.data.map((task) => task.task_id).sort()).toEqual(
      [byPerson.task_id, byAgent.task_id].sort(),
    );
    for (const { task_id } of [byPerson, byAgent]) {
      expect(
        toolRecord<TaskRecord>(await worker.call("claim_task", { task_id })),
      ).toMatchObject({
        state: "working",
        holder: "Worker",
        person: teammate.username,
      });
    }
  });

  await test.step("the planner's agent can't take or write a claimed task", async () => {
    toolRefusal(await planner.call("claim_task", { task_id: byAgent.task_id }));
    toolRefusal(
      await planner.call("add_checkpoint", {
        task_id: byAgent.task_id,
        content: "Drafted",
      }),
    );
  });

  await test.step("a release returns the task to the plan, and recorded work keeps it held", async () => {
    expect(
      toolRecord<TaskRecord>(
        await worker.call("release_task", { task_id: byAgent.task_id }),
      ),
    ).toMatchObject({
      state: "planned",
      holder: null,
    });
    expect(
      toolRecord<TaskRecord>(
        await planner.call("claim_task", { task_id: byAgent.task_id }),
      ),
    ).toMatchObject({
      state: "working",
      holder: "Planner",
      person: owner.username,
    });
    toolRecord(
      await planner.call("add_checkpoint", {
        task_id: byAgent.task_id,
        content: "Drafted the changelog",
      }),
    );
    toolRefusal(
      await planner.call("release_task", { task_id: byAgent.task_id }),
    );
  });
});
