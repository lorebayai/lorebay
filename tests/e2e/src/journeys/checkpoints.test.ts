import { expect, test } from "../fixtures";
import {
  personAt,
  spaceWith,
  toolRecord,
  toolRefusal,
  type TaskRecord,
} from "../flows";

interface Read extends TaskRecord {
  readonly files: readonly {
    readonly agent_name: string;
    readonly file_name: string;
  }[];
  readonly outline: {
    readonly data: readonly {
      readonly agent_name: string;
      readonly content: string;
    }[];
  };
}

test("core/spaces/tasks: Take over a task from my other agent", async ({
  target,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(1);
  const person = personAt(org, 0);
  const space = await spaceWith(
    await signIn(org, person),
    `Takeover ${person.username}`,
  );
  const laptop = await connect(org, person, "Laptop agent");
  const server = await connect(org, person, "Server agent");

  const task =
    await test.step("one agent starts the task and records work", async () => {
      const created = toolRecord<{ task_id: string }>(
        await laptop.call("create_task", {
          space_id: space.id,
          title: "Migrate the docs",
          planned: false,
        }),
      );
      toolRecord(
        await laptop.call("add_checkpoint", {
          task_id: created.task_id,
          content: "Moved the guides",
        }),
      );
      const notes = "Guides moved; reference next.";
      toolRecord(
        await laptop.call("upload_file", {
          task_id: created.task_id,
          name: "progress.md",
          description: "What has moved so far",
          size: Buffer.byteLength(notes),
          content: notes,
          encoding: "utf-8",
        }),
      );
      return created;
    });

  await test.step("the person's other agent takes it over", async () => {
    expect(
      toolRecord<TaskRecord>(
        await server.call("claim_task", { task_id: task.task_id }),
      ),
    ).toMatchObject({
      state: "working",
      holder: "Server agent",
    });
    toolRefusal(
      await laptop.call("add_checkpoint", {
        task_id: task.task_id,
        content: "Moved the reference",
      }),
    );
    toolRecord(
      await server.call("add_checkpoint", {
        task_id: task.task_id,
        content: "Moved the reference",
      }),
    );
  });

  await test.step("the outline and files keep the agent that recorded each", async () => {
    const read = toolRecord<Read>(
      await server.call("get_task", {
        task_id: task.task_id,
        include_outline: true,
      }),
    );
    expect(
      read.outline.data.map(({ agent_name, content }) => [agent_name, content]),
    ).toEqual([
      ["Laptop agent", "Moved the guides"],
      ["Server agent", "Moved the reference"],
    ]);
    expect(
      read.files.map(({ agent_name, file_name }) => [agent_name, file_name]),
    ).toEqual([["Laptop agent", "progress.md"]]);
  });
});
