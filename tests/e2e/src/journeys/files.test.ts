import { mkdir, readFile } from "node:fs/promises";
import { join } from "node:path";

import { expect, test } from "../fixtures";
import {
  cliItems,
  cliRecord,
  personAt,
  spaceWith,
  toolRecord,
  type TaskRecord,
} from "../flows";

interface Shown extends TaskRecord {
  readonly files: readonly {
    readonly key: string;
    readonly file_name: string;
    readonly agent_name: string;
  }[];
}

test("core/spaces/files: Attach the files my work made to my task", async ({
  target,
  signIn,
  connect,
}, testInfo) => {
  const org = await target.makeOrg(1);
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const space = await spaceWith(session, `Files ${person.username}`);
  const agent = await connect(org, person, "Recorder");
  const report = "Week 1: 12 bugs closed.\nWeek 2: 9 bugs closed.\n";
  const { task_id, key } = toolRecord<{ task_id: string; key: string }>(
    await agent.call("create_task", {
      space_id: space.id,
      title: "Write the bug report",
      planned: false,
    }),
  );

  await test.step("the agent records checkpoints and a file, then finishes", async () => {
    toolRecord(
      await agent.call("add_checkpoint", {
        task_id,
        content: "Counted week 1",
      }),
    );
    toolRecord(
      await agent.call("add_checkpoint", {
        task_id,
        content: "Counted week 2",
      }),
    );
    toolRecord(
      await agent.call("upload_file", {
        task_id,
        name: "bugs.txt",
        description: "Bugs closed each week",
        size: Buffer.byteLength(report),
        content: report,
        encoding: "utf-8",
      }),
    );
    expect(
      toolRecord<TaskRecord>(
        await agent.call("update_task", { task_id, state: "done" }),
      ).state,
    ).toBe("done");
  });

  await test.step("the person reads the task, its outline and the file on the CLI", async () => {
    const shown = cliRecord<Shown>(
      await session.cli.run("task", "show", key, "--space", space.slug),
    );
    expect(shown).toMatchObject({ state: "done", agent_name: "Recorder" });
    expect(shown.files).toHaveLength(1);
    const [file] = shown.files;
    if (!file) throw new Error("The task shows no file");
    expect(file).toMatchObject({
      file_name: "bugs.txt",
      agent_name: "Recorder",
    });
    const outline = cliItems<{ content: string }>(
      await session.cli.run("task", "outline", key, "--space", space.slug),
    );
    expect(outline.map(({ content }) => content)).toEqual([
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
    expect(await readFile(join(folder, "bugs.txt"), "utf8")).toBe(report);
  });

  await test.step("the person revokes the agent, and its token stops working", async () => {
    const agents = cliItems<{ name: string }>(
      await session.cli.run("agent", "list"),
    );
    expect(agents.map(({ name }) => name)).toContain("Recorder");
    expect(
      (await session.cli.run("agent", "revoke", "Recorder", "--yes")).exitCode,
    ).toBe(0);
    await expect(agent.call("get_task", { task_id })).rejects.toThrow();
  });
});
