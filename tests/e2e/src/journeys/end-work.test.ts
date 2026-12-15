import { expect, test } from "../fixtures";
import {
  agentNeeds,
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

test("core/spaces/tasks: End work that isn't needed, with its reason", async ({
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
  const space = await spaceWith(session, `Endings ${person.username}`);
  const agent = await connect(org, person, "Finisher");
  await joinSpace(session, agent, space, "Finisher");
  const start = async (title: string) =>
    toolRecord<{ task_id: string; key: string }>(
      await toolWrite(agent, "create_task", { space_id: space.id, title }),
    );

  const [done, failed, canceled] =
    await test.step("the agent ends work three ways", async () => {
      const done = await start("Fix the login typo");
      const failed = await start("Upgrade the database");
      const canceled = await start("Draft the old roadmap");
      // TODO(#658): Cover the required result headline and structured failure and cancel reasons.
      expect(
        toolRecord<TaskRecord>(
          await toolWrite(agent, "update_task", {
            task_id: done.task_id,
            result: "Fixed the typo on the sign-in page.",
            state: "done",
          }),
        ).state,
      ).toBe("done");
      const failedReason = "The migration timed out";
      expect(
        toolRecord<TaskRecord>(
          await toolWrite(agent, "update_task", {
            task_id: failed.task_id,
            state: "failed",
            state_reason: failedReason,
          }),
        ).state,
      ).toBe("failed");
      const canceledReason = "The roadmap moved";
      expect(
        toolRecord<TaskRecord>(
          await toolWrite(agent, "update_task", {
            task_id: canceled.task_id,
            state: "canceled",
            state_reason: canceledReason,
          }),
        ).state,
      ).toBe("canceled");
      return [
        { ...done, state: "done" },
        { ...failed, state: "failed", reason: failedReason },
        { ...canceled, state: "canceled", reason: canceledReason },
      ] as const;
    });

  const ended = [done, failed, canceled];
  await test.step("ended work stays ended", async () => {
    // TODO(#752): Exercise the next attempt after a reviewer requests changes.
    for (const { task_id } of ended) {
      toolRefusal(await toolWrite(agent, "claim_task", { task_id }));
      toolRefusal(
        await toolWrite(agent, "update_task", { task_id, state: "working" }),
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

  // TODO(#658): Exercise a person's cancellation after abandonment, with a preview and confirmation.
  await test.step("the person tells them apart", async () => {
    const show = async (key: string) =>
      cliRecord<TaskRecord>(
        await session.cli.run("task", "show", key, "--space", space.slug),
      );
    expect((await show(done.key)).state).toBe("done");
    const failedTask = await show(failed.key);
    expect(failedTask.state).toBe("failed");
    expect(failedTask.state_reason).toContain(failed.reason);
    const canceledTask = await show(canceled.key);
    expect(canceledTask.state).toBe("canceled");
    expect(canceledTask.state_reason).toContain(canceled.reason);
  });
});
