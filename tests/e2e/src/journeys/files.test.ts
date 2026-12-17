import { mkdir, readFile } from "node:fs/promises";
import { join } from "node:path";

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
import { McpAuthenticationChallenge } from "../mcp";

interface Shown extends TaskRecord {
  readonly files: readonly {
    readonly key: string;
    readonly file_name: string;
    readonly agent_name: string;
  }[];
}

test("core/spaces/files: Attach the files my work made to my task", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}, testInfo) => {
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
  const space = await spaceWith(session, `Files ${person.username}`);
  const agent = await connect(org, person, "Recorder");
  await joinSpace(session, agent, space, "Recorder");
  const report = "Week 1: 12 bugs closed.\nWeek 2: 9 bugs closed.\n";
  const { task_id, key } =
    await test.step("the agent records its work and a file, then finishes", async () => {
      const task = toolRecord<{ task_id: string; key: string }>(
        await toolWrite(agent, "create_task", {
          space_id: space.id,
          title: "Write the bug report",
        }),
      );
      toolRecord(
        await toolWrite(agent, "add_checkpoint", {
          task_id: task.task_id,
          headline: "Counted week 1",
        }),
      );
      toolRecord(
        await toolWrite(agent, "add_checkpoint", {
          task_id: task.task_id,
          headline: "Counted week 2",
        }),
      );
      toolRecord(
        await toolWrite(agent, "upload_file", {
          task_id: task.task_id,
          name: "bugs.txt",
          description: "Bugs closed each week",
          size: Buffer.byteLength(report),
          content: report,
          encoding: "utf-8",
        }),
      );
      expect(
        toolRecord<TaskRecord>(
          await toolWrite(agent, "update_task", {
            task_id: task.task_id,
            result: {
              headline: "Closed 21 bugs in two weeks.",
              next: "See bugs.txt for the weekly counts.",
            },
            state: "done",
          }),
        ).state,
      ).toBe("done");
      return task;
    });

  await test.step("a finished task takes no more files", async () => {
    const summary = "21 bugs closed.";
    toolRefusal(
      await toolWrite(agent, "upload_file", {
        task_id,
        name: "summary.txt",
        description: "Total bugs closed",
        size: Buffer.byteLength(summary),
        content: summary,
        encoding: "utf-8",
      }),
    );
  });

  await test.step("the person reads the task, its outline and the file", async () => {
    const shown = cliRecord<Shown>(
      await session.cli.run("task", "show", key, "--space", space.slug),
    );
    expect(shown).toMatchObject({ state: "done", agent_name: "Recorder" });
    expect(
      shown.files.map(({ file_name, agent_name }) => [file_name, agent_name]),
    ).toEqual([["bugs.txt", "Recorder"]]);
    const [file] = shown.files;
    if (!file) throw new Error("The task shows no file");
    await expectAgentOutline(agent, task_id, [
      "Counted week 2",
      "Counted week 1",
    ]);
    const outline = cliItems<{ headline: string }>(
      await session.cli.run("task", "outline", key, "--space", space.slug),
    );
    expect(outline.map(({ headline }) => headline)).toEqual([
      "Counted week 1",
      "Counted week 2",
    ]);
    const folder = testInfo.outputPath("downloads");
    await mkdir(folder, { recursive: true });
    const downloaded = await session.cli.run(
      "file",
      "download",
      file.key,
      "--space",
      space.slug,
      "--to",
      folder,
    );
    expect(downloaded.exitCode).toBe(0);
    expect(await readFile(join(folder, "bugs.txt"))).toEqual(
      Buffer.from(report),
    );
  });

  await test.step("the person revokes the agent", async () => {
    const agents = cliItems<{ id: string; name: string }>(
      await session.cli.run("agent", "list"),
    );
    expect(agents.map(({ name }) => name)).toContain("Recorder");
    const recorder = agents.find(({ name }) => name === "Recorder");
    if (!recorder) throw new Error("The agent list has no Recorder");
    // TODO(#659): Check that disconnect also cancels started tasks and returns planned tasks to the plan.
    expect(
      (await session.cli.run("agent", "disconnect", recorder.id, "--yes"))
        .exitCode,
    ).toBe(0);
    await expect(agent.call("get_task", { task_id })).rejects.toThrow(
      McpAuthenticationChallenge,
    );
  });
});
