import { expect, test } from "../fixtures";
import {
  personAt,
  spaceWith,
  toolRecord,
  toolRefusal,
  type TaskRecord,
} from "../flows";

interface Results {
  readonly results: {
    readonly data: readonly {
      readonly version: number;
      readonly result: string;
      readonly agent_name: string;
    }[];
  };
}

test("core/spaces/tasks: Hand off my work as a result", async ({
  target,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(1);
  const person = personAt(org, 0);
  const space = await spaceWith(
    await signIn(org, person),
    `Results ${person.username}`,
  );
  const agent = await connect(org, person, "Writer");
  const { task_id } = toolRecord<{ task_id: string }>(
    await agent.call("create_task", {
      space_id: space.id,
      title: "Summarize the survey",
      planned: false,
    }),
  );

  await test.step("the agent writes a result, then a new version of it", async () => {
    expect(
      toolRecord<TaskRecord>(
        await agent.call("update_task", {
          task_id,
          result: "Most people want dark mode.",
        }),
      ),
    ).toMatchObject({ result_version: 1 });
    expect(
      toolRecord<TaskRecord>(
        await agent.call("update_task", {
          task_id,
          result: "Most people want dark mode and search.",
          result_version: 1,
        }),
      ),
    ).toMatchObject({ result_version: 2 });
  });

  await test.step("a write over a result it didn't read is refused", async () => {
    toolRefusal(
      await agent.call("update_task", {
        task_id,
        result: "Nobody answered.",
        result_version: 1,
      }),
    );
  });

  await test.step("the history lists every version with its writer, newest first", async () => {
    const read = toolRecord<Results>(
      await agent.call("get_task", { task_id, include_results: true }),
    );
    expect(
      read.results.data.map(({ version, result, agent_name }) => [
        version,
        result,
        agent_name,
      ]),
    ).toEqual([
      [2, "Most people want dark mode and search.", "Writer"],
      [1, "Most people want dark mode.", "Writer"],
    ]);
  });
});
