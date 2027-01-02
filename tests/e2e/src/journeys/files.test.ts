import { mkdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import type { Page } from "@playwright/test";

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

function canRecordFiles(scene: Parameters<typeof needsWithRefusals>[0]) {
  return needsWithRefusals(
    scene,
    ...signInNeeds,
    "surface.web_api",
    ...agentNeeds,
  );
}

test("core/spaces/files: Attach the files my work made to my task", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}, testInfo) => {
  const org = await target.makeOrg(1);
  if (!(await canRecordFiles({ discovery, page, org }))) return;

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
          session.page.getByText(fileName, { exact: true }),
        ).toBeVisible();
        await expect(
          session.page.getByRole("button", { name: "Display", exact: true }),
        ).toBeVisible();
        await expect(
          session.page.getByRole("button", { name: "Files", exact: true }),
        ).toBeHidden();
        await expect(
          session.page.getByRole("list", { name: "Latest results" }),
        ).toBeHidden();
        const searchReleased = test.needs("surface.file_search");
        if (!searchReleased) {
          const badSearch = new URL(filesAddress.href);
          badSearch.searchParams.set("q", "week");
          await session.page.goto(badSearch.href);
          await expect(
            session.page.getByText("Files didn’t load", { exact: true }),
          ).toBeVisible();
          await expect(
            session.page.getByRole("searchbox", { name: "Search files" }),
          ).toHaveValue("week");
          await session.page.goto(filesAddress.href);
        }
      }
    }

    if (!spacePagesReleased) {
      await session.page.goto(fileAddress.href);
      await expectLinkNotice(session.page);
    } else {
      if (filesReleased) {
        await session.page
          .getByRole("button", {
            name: new RegExp(`^${fileName.replace(".", "\\.")}\\b`),
          })
          .click();
        await expect(
          session.page.getByRole("heading", {
            level: 1,
            name: fileName,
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
  const versions = [];
  for (const [description, line] of [
    ["Draft weekly counts", "Draft count: 12\u2028- Check the forecast"],
    ["Published weekly counts", "Published count: 9"],
  ] as const) {
    versions.push(
      toolRecord<{ id: string; version: number; short_link?: string }>(
        await uploadText(
          agent,
          task_id,
          name,
          description,
          `# Weekly report\n\n${line}\n`,
        ),
      ),
    );
  }
  const [draft, file] = versions;
  expect(draft?.version).toBe(1);
  if (!file) throw new Error("The published upload returned no file");
  expect(file.version).toBe(2);
  const link = toolRecord<{ id: string }>(
    await toolWrite(agent, "link_file", {
      task_id,
      address: "https://reports.example.com/weekly",
      title: "Weekly reports archive",
    }),
  );
  toolRecord(
    await toolWrite(agent, "finish_task", {
      task_id,
      state: "done",
      result: { headline: "Published the weekly report." },
    }),
  );
  return { ...file, key, linkId: link.id };
}

// A preview turning ready replaces the toolbar, which closes its open menu.
async function chooseFileAction(page: Page, name: "Details" | "Versions") {
  const item = page.getByRole("menuitem", { name });
  await expect(async () => {
    if (!(await item.isVisible())) {
      await page
        .getByRole("button", { name: "More file actions" })
        .click({ timeout: 2_000 });
    }
    await item.click({ timeout: 2_000 });
  }).toPass({ timeout: 15_000 });
}

// A preparing preview has no Versions button, and its inline list has no Compare.
async function openVersions(page: Page) {
  await chooseFileAction(page, "Versions");
  return page
    .getByRole("dialog", { name: "Versions" })
    .getByRole("region", { name: "Versions" });
}

async function checkRestoreInDetails(page: Page) {
  await chooseFileAction(page, "Details");
  // A preparing preview shows Details on the page; a ready one shows them in a panel.
  const hide = page.getByRole("button", { name: "Hide details" });
  const panel = page.getByRole("dialog", { name: "Details" });
  await expect(
    panel.or(page.getByRole("article").filter({ has: hide })),
  ).toContainText(/Restored by .+ from version 1/u);
  await hide.or(panel.getByRole("button", { name: "Close the panel" })).click();
  await expect(panel.or(hide)).toBeHidden();
}

async function restoreAfterLosingReply(page: Page, address: URL) {
  const versions = await openVersions(page);
  const restore = versions.getByRole("button", {
    name: "Use this version again, version 1",
  });
  await restore.click();
  const dialog = page.getByRole("alertdialog", {
    name: "Use this version again?",
  });
  const confirm = dialog.getByRole("button", {
    name: "Use this version again",
  });
  await page.route(
    address.href,
    async (route) => {
      const response = await route.fetch();
      expect(response.ok()).toBe(true);
      await page.route("**/web/file-detail?*", (read) => read.abort(), {
        times: 1,
      });
      await route.abort();
    },
    { times: 1 },
  );
  await confirm.click();
  await expect(
    dialog.getByText("Couldn’t check the version history."),
  ).toBeVisible();
  await expect(confirm).toBeDisabled();
  const failRead = Promise.withResolvers<undefined>();
  await page.route(
    "**/web/file-detail?*",
    async (read) => {
      await failRead.promise;
      await read.abort();
    },
    { times: 1 },
  );
  try {
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(restore).toHaveCount(0);
  } finally {
    failRead.resolve(undefined);
  }
  await page.getByRole("button", { name: "Try again" }).click();
  await checkRestoreInDetails(page);
  const reloaded = await openVersions(page);
  await expect(
    reloaded.getByRole("link", { name: /^Version 3/u }),
  ).toBeVisible();
  await expect(reloaded.getByRole("link", { name: /^Version 4/u })).toHaveCount(
    0,
  );
}

async function readPublishedComparison(reader: Page, address: URL) {
  await openVersions(reader);
  await reader.getByRole("button", { name: "Compare", exact: true }).click();
  await expect(reader).toHaveURL(/\?compare=2\.\.3$/u);
  await reader.goBack();
  await expect(reader).toHaveURL(address.href);
  await reader.goto(`${address.href}?compare=1..2&v=bad`);
  await expect(
    reader.getByText("Published weekly counts", { exact: true }),
  ).toBeVisible();
  const source = reader.getByRole("button", { name: "Source" });
  await source.click();
  const preview = reader.getByRole("region", { name: "File preview" });
  await expect(preview.getByText(/^- .*Draft.*count:.*12/u)).toBeVisible();
  await expect(preview.getByText(/^\+ .*Published.*count:.*9/u)).toBeVisible();
  await expect(
    reader.getByRole("button", { name: /^Use this version again/u }),
  ).toHaveCount(0);
  await reader.reload();
  await expect(reader).toHaveURL(
    (url) => url.searchParams.get("compare") === "1..2",
  );
  await expect(source).toBeVisible();
  const secondTab = await reader.context().newPage();
  await secondTab.goto(reader.url());
  const picker = secondTab.getByRole("button", { name: "Compare with" });
  const toVersion = secondTab.getByRole("combobox", { name: "To version" });
  await expect(picker.or(toVersion)).toBeVisible();
  if (await picker.isVisible()) {
    await expect(
      secondTab.getByRole("button", { name: /^Version 2\b.*To version/u }),
    ).toBeVisible();
    await picker.click();
  }
  await expect(toVersion).toContainText("Version 2");
  await secondTab.close();
  await reader.goto(`${address.href}?compare=1..3`);
  await expect(
    preview.getByText("Both versions have the same text."),
  ).toBeVisible();
  await expect(source).toHaveCount(0);
}

test("web/spaces/files: Restore an earlier version and compare as a member", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(2);
  if (!(await canRecordFiles({ discovery, page, org }))) return;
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
  const reader = (await signIn(org, member)).page;
  const link = at(web, `${org.slug}/${space.slug}/files/${file.linkId}`);
  await reader.goto(`${link.href}?compare=1..2`);
  await expect(reader).toHaveURL(link.href);
  await expect(
    reader.getByRole("heading", { name: "Weekly reports archive" }),
  ).toBeVisible();
  await expect(reader.getByText(/the current version\./u)).toHaveCount(0);
  const previews = test.needs("surface.previews");
  await reader.goto(`${address.href}?compare=2..3`);
  if (previews) {
    await expect(reader.getByText(/A version in .* isn’t kept/u)).toBeVisible();
  }
  await expect(reader).toHaveURL(address.href);
  await restoreAfterLosingReply(owner.page, address);
  await reader.evaluate(() => {
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await checkRestoreInDetails(reader);
  await expect(
    reader.getByRole("combobox", { name: "To version" }),
  ).toHaveCount(0);
  if (previews) await readPublishedComparison(reader, address);
  else {
    await reader.goto(`${address.href}?compare=1..2`);
    await expect(reader).toHaveURL(address.href);
    const readerVersions = await openVersions(reader);
    await expect(
      readerVersions.getByRole("link", { name: /^Version 3/u }),
    ).toBeVisible();
    await expect(
      reader.getByRole("button", { name: "Compare", exact: true }),
    ).toHaveCount(0);
  }
  if (test.needs("surface.short_links")) {
    if (!file.short_link) throw new Error("The upload returned no short link");
    await reader.goto(`${file.short_link}?compare=2..2&r=1`);
    await expect(
      reader.getByText("Published weekly counts", { exact: true }),
    ).toBeVisible();
  }

  await new TaskPage(owner.page, web).open(org.slug, space.slug, file.key);
  await owner.page.getByRole("tab", { name, exact: true }).click();
  await expect(
    owner.page.getByText("Published count: 9", { exact: true }),
  ).toBeVisible();
});
