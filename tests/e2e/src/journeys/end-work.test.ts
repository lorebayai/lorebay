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
      toolRefusal(
        await toolWrite(agent, "update_task", {
          task_id: done.task_id,
          result: { body: "Fixed the typo on the sign-in page." },
          state: "done",
        }),
      );
      const doneResult = {
        headline: "Fixed the typo on the sign-in page.",
        body: "Updated the label on the sign-in form.",
      };
      expect(
        toolRecord<TaskRecord>(
          await toolWrite(agent, "update_task", {
            task_id: done.task_id,
            result: doneResult,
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
          await toolWrite(agent, "update_task", {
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
          await toolWrite(agent, "update_task", {
            task_id: canceled.task_id,
            state: "canceled",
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
    const path = `/v1/namespaces/${org.slug}/spaces/${space.id}/tasks/${abandoned.key}/cancel`;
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
});
