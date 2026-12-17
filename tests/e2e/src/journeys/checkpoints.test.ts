import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliItems,
  cliRecord,
  expectAgentOutline,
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

interface Shown extends TaskRecord {
  readonly latest_checkpoint: {
    readonly headline: string;
    readonly at: string;
  } | null;
  readonly files: readonly {
    readonly file_name: string;
    readonly agent_name: string;
  }[];
}

test("core/spaces/tasks: Record progress with checkpoints", async ({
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
  const space = await spaceWith(session, `Checkpoints ${person.username}`);
  const laptop = await connect(org, person, "Laptop agent");
  const server = await connect(org, person, "Server agent");
  await joinSpace(session, laptop, space, "Laptop agent");
  await joinSpace(session, server, space, "Server agent");

  const { task_id, key } =
    await test.step("an agent records its work", async () => {
      const task = toolRecord<{ task_id: string; key: string }>(
        await toolWrite(laptop, "create_task", {
          space_id: space.id,
          title: "Migrate the docs",
        }),
      );
      toolRecord(
        await toolWrite(laptop, "add_checkpoint", {
          task_id: task.task_id,
          headline: "Moved the guides",
        }),
      );
      const notes = "Guides moved; reference next.";
      toolRecord(
        await toolWrite(laptop, "upload_file", {
          task_id: task.task_id,
          name: "progress.md",
          description: "What has moved so far",
          size: Buffer.byteLength(notes),
          content: notes,
          encoding: "utf-8",
        }),
      );
      return task;
    });

  await test.step("the person's other agent can't write to it", async () => {
    toolRefusal(await toolWrite(server, "claim_task", { task_id }));
    toolRefusal(
      await toolWrite(server, "add_checkpoint", {
        task_id,
        headline: "Started the reference",
      }),
    );
    const notes = "Reference migration notes";
    toolRefusal(
      await toolWrite(server, "upload_file", {
        task_id,
        name: "notes.md",
        description: "Notes on the reference",
        size: Buffer.byteLength(notes),
        content: notes,
        encoding: "utf-8",
      }),
    );
    toolRecord(
      await toolWrite(laptop, "add_checkpoint", {
        task_id,
        headline: "Moved the reference",
      }),
    );
  });

  await test.step("the person reads where the work stands", async () => {
    await expectAgentOutline(laptop, task_id, [
      "Moved the reference",
      "Moved the guides",
    ]);
    const outline = cliItems<{ agent: { name: string }; headline: string }>(
      await session.cli.run("task", "outline", key, "--space", space.slug),
    );
    expect(
      outline.map(({ agent, headline }) => [agent.name, headline]),
    ).toEqual([
      ["Laptop agent", "Moved the guides"],
      ["Laptop agent", "Moved the reference"],
    ]);
    const shown = cliRecord<Shown>(
      await session.cli.run("task", "show", key, "--space", space.slug),
    );
    expect(shown.state).toBe("working");
    expect(shown.latest_checkpoint?.headline).toBe("Moved the reference");
    expect(
      shown.files.map(({ file_name, agent_name }) => [file_name, agent_name]),
    ).toEqual([["progress.md", "Laptop agent"]]);
  });
});
