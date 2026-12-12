import { expect, test } from "../fixtures";
import {
  cliRecord,
  personAt,
  spaceWith,
  toolRecord,
  toolRefusal,
  type TaskRecord,
} from "../flows";

test("core/spaces/tasks: End work that isn't needed, with its reason", async ({
  target,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(1);
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const space = await spaceWith(session, `Endings ${person.username}`);
  const agent = await connect(org, person, "Finisher");
  const start = async (title: string) =>
    toolRecord<{ task_id: string }>(
      await agent.call("create_task", {
        space_id: space.id,
        title,
        planned: false,
      }),
    ).task_id;
  const change = (task_id: string, fields: Record<string, string>) =>
    agent.call("update_task", { task_id, ...fields });

  const done = await start("Fix the login typo");
  const failed = await start("Upgrade the database");
  const canceled = await start("Draft the old roadmap");

  await test.step("the agent ends tasks as done, failed and canceled", async () => {
    expect(
      toolRecord<TaskRecord>(await change(done, { state: "done" })).state,
    ).toBe("done");
    expect(
      toolRecord<TaskRecord>(
        await change(failed, {
          state: "failed",
          state_reason: "The migration timed out",
        }),
      ),
    ).toMatchObject({
      state: "failed",
      state_reason: "The migration timed out",
    });
    expect(
      toolRecord<TaskRecord>(
        await change(canceled, {
          state: "canceled",
          state_reason: "The roadmap moved",
        }),
      ),
    ).toMatchObject({ state: "canceled", state_reason: "The roadmap moved" });
  });

  await test.step("only a done task reopens", async () => {
    expect(
      toolRecord<TaskRecord>(await change(done, { state: "working" })),
    ).toMatchObject({
      state: "working",
      holder: "Finisher",
    });
    toolRefusal(await change(failed, { state: "working" }));
    toolRefusal(await change(canceled, { state: "working" }));
  });

  await test.step("the person cancels a running task, and the agent sees why", async () => {
    cliRecord(
      await session.cli.run(
        "task",
        "cancel",
        done,
        "--reason",
        "Fixed elsewhere",
        "--space",
        space.slug,
      ),
    );
    expect(
      toolRecord<TaskRecord>(await agent.call("get_task", { task_id: done })),
    ).toMatchObject({
      state: "canceled",
      state_reason: "Fixed elsewhere",
      state_changed_by: person.username,
      holder: null,
    });
  });
});
