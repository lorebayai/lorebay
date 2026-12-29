import { mkdir, readFile } from "node:fs/promises";
import { join } from "node:path";

import { at } from "../address";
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
import { McpAuthenticationChallenge, type Agent } from "../mcp";
import { expectLinkNotice } from "../pages/notices";
import { TaskPage } from "../pages/tasks";

interface Shown extends TaskRecord {
  readonly files: readonly {
    readonly key: string;
    readonly file_name: string;
    readonly agent_name: string;
  }[];
}

const fileName = "bugs résumé.txt";

function uploadText(
  agent: Agent,
  task_id: string,
  name: string,
  description: string,
  content: string,
) {
  return toolWrite(agent, "upload_file", {
    task_id,
    name,
    description,
    size: Buffer.byteLength(content),
    content,
    encoding: "utf-8",
  });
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
        await toolWrite(agent, "start_task", {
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
        await uploadText(
          agent,
          task.task_id,
          fileName,
          "Bugs closed each week",
          report,
        ),
      );
      expect(
        toolRecord<TaskRecord>(
          await toolWrite(agent, "finish_task", {
            task_id: task.task_id,
            result: {
              headline: "Closed 21 bugs in two weeks.",
              next: `See ${fileName} for the weekly counts.`,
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
    ).toEqual([[fileName, "Recorder"]]);
    const [file] = shown.files;
    if (!file) throw new Error("The task shows no file");
    await expectAgentOutline(agent, task_id, [
      "Counted week 2",
      "Counted week 1",
    ]);
    const outline = cliItems<{ headline: string }>(
      await session.cli.run("task", "history", key, "--space", space.slug),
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
    expect(await readFile(join(folder, fileName))).toEqual(Buffer.from(report));

    const web = org.web ?? discovery.bases.web;
    const filesAddress = at(
      web,
      `${encodeURIComponent(org.slug)}/${encodeURIComponent(space.slug)}/files`,
    );
    const fileAddress = at(
      web,
      `${encodeURIComponent(org.slug)}/${encodeURIComponent(space.slug)}/files/${encodeURIComponent(key)}/${encodeURIComponent(fileName)}`,
    );
    const filesReleased = test.needs("surface.files_page");
    const spacePagesReleased = test.needs("surface.space_pages");

    if (!filesReleased) {
      await session.page.goto(filesAddress.href);
      await expectLinkNotice(session.page);
    } else {
      await session.page.goto(filesAddress.href);
      await expect(
        session.page.getByRole("heading", {
          level: 1,
          name: "Files",
          exact: true,
        }),
      ).toBeVisible();
      if (spacePagesReleased) {
        await expect(
          session.page.getByText(/Write the bug report/),
        ).toBeVisible();
        await expect(
          session.page.getByText(fileName, { exact: true }),
        ).toBeVisible();
        await expect(
          session.page.getByRole("button", { name: "All files", exact: true }),
        ).toBeHidden();
        await expect(
          session.page.getByRole("list", { name: "Latest results" }),
        ).toBeHidden();
      }
    }

    if (!spacePagesReleased) {
      await session.page.goto(fileAddress.href);
      await expectLinkNotice(session.page);
    } else {
      const filePanel = session.page.getByRole("complementary", {
        name: `File \u2068${fileName}\u2069`,
        exact: true,
      });
      if (filesReleased) {
        await session.page
          .getByRole("button", {
            name: new RegExp(`^${fileName.replace(".", "\\.")}\\b`),
          })
          .click();
        await expect(filePanel).toBeVisible();
        await expect(
          filePanel.getByRole("heading", {
            level: 2,
            name: fileName,
            exact: true,
          }),
        ).toBeVisible();
        await filePanel.press("Escape");
        await expect(filePanel).toBeHidden();
        await expect(
          session.page.getByRole("heading", {
            level: 1,
            name: "Files",
            exact: true,
          }),
        ).toBeVisible();
      }

      const taskPage = new TaskPage(session.page, web);
      await taskPage.open(org.slug, space.slug, key);
      await taskPage.expectTitle("Write the bug report");

      await session.page.goto(fileAddress.href);
      await expect(
        session.page.getByRole("heading", {
          level: 1,
          name: fileName,
          exact: true,
        }),
      ).toBeVisible();
      const [download] = await Promise.all([
        session.page.waitForEvent("download"),
        session.page
          .getByRole("button", { name: "Download", exact: true })
          .first()
          .click(),
      ]);
      expect(download.suggestedFilename()).toBe(fileName);
      const downloadPath = await download.path();
      if (!downloadPath) throw new Error("Download produced no local file");
      expect(await readFile(downloadPath)).toEqual(Buffer.from(report));
    }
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

async function publishTwoVersions(agent: Agent, spaceId: string, name: string) {
  const { task_id, key } = toolRecord<{ task_id: string; key: string }>(
    await toolWrite(agent, "start_task", {
      space_id: spaceId,
      title: "Publish the weekly report",
    }),
  );
  toolRecord(
    await uploadText(
      agent,
      task_id,
      name,
      "Weekly bug counts",
      "# Weekly report\n\nDraft count: 12\n",
    ),
  );
  const file = toolRecord<{ id: string; version: number }>(
    await uploadText(
      agent,
      task_id,
      name,
      "Weekly bug counts",
      "# Weekly report\n\nPublished count: 9\n\n",
    ),
  );
  expect(file.version).toBe(2);
  toolRecord(
    await toolWrite(agent, "finish_task", {
      task_id,
      state: "done",
      result: { headline: "Published the weekly report." },
    }),
  );
  return { ...file, key };
}

test("web/spaces/files: Restore an earlier version and compare as a member", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(2);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      "surface.web_api",
      ...agentNeeds,
    ))
  )
    return;
  const [lead, member] = [personAt(org, 0), personAt(org, 1)];
  const owner = await signIn(org, lead);
  const space = await spaceWith(owner, "Weekly reports", [
    [member, "contributor"],
  ]);
  const agent = await connect(org, lead, "Recorder");
  await joinSpace(owner, agent, space, "Recorder");
  const name = "weekly-report.md";
  const file = await publishTwoVersions(agent, space.id, name);
  const web = org.web ?? discovery.bases.web;
  const address = at(web, `${org.slug}/${space.slug}/files/${file.id}`);
  await owner.page.goto(address.href);
  if (!test.needs("surface.space_pages")) {
    await expectLinkNotice(owner.page);
    return;
  }
  const versions = owner.page.getByRole("region", { name: "Versions" });
  await versions.getByRole("button", { name: "Restore v1…" }).click();
  const confirm = owner.page.getByRole("alertdialog", {
    name: "Restore file v1?",
  });
  await confirm.getByRole("button", { name: "Restore version" }).click();
  await expect(versions).toContainText(/Restored by .+ from v1/u);
  await expect(versions.getByRole("link", { name: /^File v3/u })).toBeVisible();

  const reader = (await signIn(org, member)).page;
  await reader.goto(address.href);
  await reader.getByRole("button", { name: "Compare v2 and v3" }).click();
  await expect(reader).toHaveURL(/\?compare=2\.\.3$/u);
  await reader.goBack();
  await expect(reader).toHaveURL(address.href);
  await reader.goto(`${address.href}?compare=1..2&v=bad`);
  const source = reader.getByRole("button", { name: "Source" });
  await source.click();
  const preview = reader.getByRole("region", { name: "File preview" });
  await expect(preview).toContainText("- Draft count: 12");
  await expect(preview).toContainText("+ Published count: 9");
  await expect(reader.getByRole("button", { name: /^Restore v/u })).toHaveCount(
    0,
  );
  await reader.reload();
  await expect(reader).toHaveURL(
    (url) => url.searchParams.get("compare") === "1..2",
  );
  await expect(source).toBeVisible();
  const secondTab = await reader.context().newPage();
  await secondTab.goto(reader.url());
  await expect(
    secondTab.getByRole("combobox", { name: "To version" }),
  ).toContainText("File v2");
  await secondTab.close();

  await new TaskPage(owner.page, web).open(org.slug, space.slug, file.key);
  await owner.page.getByRole("tab", { name, exact: true }).click();
  await expect(
    owner.page.getByText("Published count: 9", { exact: true }),
  ).toBeVisible();
});
