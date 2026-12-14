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
  toolWrite,
  type TaskRecord,
} from "../flows";

interface Results {
  readonly results: {
    readonly items: readonly {
      readonly version: number;
      readonly result: string;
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
  const result = "Most people want dark mode and search.";
  const { task_id, key } =
    await test.step("the agent ends its task with a result", async () => {
      const task = toolRecord<{ task_id: string; key: string }>(
        await toolWrite(agent, "create_task", {
          space_id: space.id,
          title: "Summarize the survey",
        }),
      );
      // TODO(#658): Cover the required result headline and one result version per completed attempt.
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
