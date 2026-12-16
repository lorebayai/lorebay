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
  type TaskResultRecord,
} from "../flows";

interface Results {
  readonly results: {
    readonly items: readonly {
      readonly version: number;
      readonly result: TaskResultRecord;
      readonly agent_name: string;
    }[];
  };
}

test("core/spaces/tasks: Hand off my work as a result", async ({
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
  const space = await spaceWith(session, `Results ${person.username}`);
  const agent = await connect(org, person, "Writer");
  await joinSpace(session, agent, space, "Writer");
  const result: TaskResultRecord = {
    headline: "Most people want dark mode and search.",
    body: "Top requests across 40 survey responses.",
  };
  const { task_id, key } =
    await test.step("the agent drafts a result, then ends its task with a headline", async () => {
      const task = toolRecord<{ task_id: string; key: string }>(
        await toolWrite(agent, "create_task", {
          space_id: space.id,
          title: "Summarize the survey",
        }),
      );
      expect(
        toolRecord<TaskRecord>(
          await toolWrite(agent, "update_task", {
            task_id: task.task_id,
            result: { body: "First draft notes." },
          }),
        ),
      ).toMatchObject({ state: "working", result_version: 0 });
      toolRefusal(
        await toolWrite(agent, "update_task", {
          task_id: task.task_id,
          state: "done",
        }),
      );
      expect(
        toolRecord<TaskRecord>(
          await toolWrite(agent, "update_task", {
            task_id: task.task_id,
            result,
            state: "done",
          }),
        ),
      ).toMatchObject({ state: "done", result_version: 1 });
      return task;
    });

  await test.step("the person reads the result", async () => {
    const shown = cliRecord<TaskRecord>(
      await session.cli.run("task", "show", key, "--space", space.slug),
    );
    expect(shown).toMatchObject({
      state: "done",
      agent_name: "Writer",
      result,
      result_version: 1,
    });
  });

  await test.step("the agent reads the result back", async () => {
    const read = toolRecord<Results>(
      await agent.call("get_task", { task_id, include_results: true }),
    );
    expect(
      read.results.items.map(({ version, result, agent_name }) => [
        version,
        result,
        agent_name,
      ]),
    ).toEqual([[1, result, "Writer"]]);
  });
});
