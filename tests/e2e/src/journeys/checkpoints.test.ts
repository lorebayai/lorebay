import type { Locator, Page } from "@playwright/test";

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
import { expectLinkNotice } from "../pages/notices";
import { TaskPage } from "../pages/tasks";

async function openBarRequest(page: Page, title: string): Promise<Locator> {
  const button = page.getByRole("button", {
    name: /^(Open question|Open approval|Answer|Approve)$/u,
  });
  const panel = page
    .getByRole("article", { name: "Request", exact: true })
    .or(page.getByRole("dialog", { name: title }));
  await expect(async () => {
    // Retries clicks lost before hydration without re-clicking once a queued request stays behind.
    if (!(await panel.isVisible())) await button.click();
    await expect(panel).toBeVisible({ timeout: 1000 });
  }).toPass({ timeout: 10_000 });
  return panel;
}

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
  const org = await target.makeOrg(2);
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
  const colleague = personAt(org, 1);
  const space = await spaceWith(session, `Checkpoints ${person.username}`, [
    [colleague, "viewer"],
  ]);
  const laptop = await connect(org, person, "Laptop agent");
  const server = await connect(org, person, "Server agent");
  await joinSpace(session, laptop, space, "Laptop agent");
  await joinSpace(session, server, space, "Server agent");

  const { task_id, key } =
    await test.step("an agent records its work", async () => {
      const task = toolRecord<{ task_id: string; key: string }>(
        await toolWrite(laptop, "start_task", {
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
      await session.cli.run("task", "history", key, "--space", space.slug),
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

  await test.step("the agent picks the work up from its outline", async () => {
    const { short_link, text } = toolRecord<{
      short_link: string | null;
      text: string;
    }>(await laptop.call("get_task_outline", { task_id }));
    expect(text).toContain("Moved the reference");
    const printed = await session.cli.runPlain(
      "task",
      "outline",
      key,
      "--space",
      space.slug,
    );
    expect(printed.exitCode).toBe(0);
    // The CLI prints the short link above the outline; only the reader's marks differ.
    const header = short_link ? `Short link: ${short_link}\n` : "";
    const body = text.replaceAll(" (you)", "");
    expect(printed.stdout.trimEnd()).toBe(`${header}${body}`);
  });

  const taskPage = new TaskPage(session.page, org.web ?? discovery.bases.web);
  const pages = test.needs("surface.space_pages");
  if (pages) {
    await test.step("the person reads the working task's latest checkpoint on its page", async () => {
      await taskPage.open(org.slug, space.slug, key);
      await taskPage.expectTitle("Migrate the docs");
      await taskPage.expectState("Working");
      await taskPage.expectLatestCheckpoint(
        "Laptop agent",
        "Moved the reference",
      );
    });
  }

  const live = pages && test.needs("surface.live_view");
  const record = async (number: number) => {
    toolRecord(
      await toolWrite(laptop, "add_checkpoint", {
        task_id,
        headline: `Moved checkpoint ${String(number)}`,
      }),
    );
  };
  if (live) {
    await test.step("two people follow the run live and see its next checkpoint", async () => {
      await taskPage.openLive(org.slug, space.slug, key);
      await taskPage.chooseLiveView("Outline");
      await taskPage.expectLiveCheckpoint("Moved the reference");
      const viewer = await signIn(org, colleague);
      const watching = new TaskPage(
        viewer.page,
        org.web ?? discovery.bases.web,
      );
      await watching.openLive(org.slug, space.slug, key);
      await watching.chooseLiveView("Outline");
      if (test.needs("surface.presence")) {
        await watching.expectLooking(person.username);
        await taskPage.expectLooking(colleague.username);
      }
      await record(3);
      await taskPage.expectLiveCheckpoint("Moved checkpoint 3");
      await watching.expectLiveCheckpoint("Moved checkpoint 3");
    });

    const [spaces] = toolRecord<{ items: { caller_person_id: string }[] }>(
      await laptop.call("list_spaces", {}),
    ).items;
    const to = spaces?.caller_person_id;

    await test.step("the person's picked answer stays as a receipt", async () => {
      toolRecord(
        await toolWrite(laptop, "ask_question", {
          task_id,
          space_id: space.id,
          to,
          question: "Keep the old pages?",
          options: [{ label: "Keep them" }, { label: "Move them" }],
        }),
      );
      await taskPage.openLive(org.slug, space.slug, key);
      const panel = await openBarRequest(session.page, "Keep the old pages?");
      await panel.getByRole("button", { name: "Move them" }).click();
      // The answer is held for undo before it is sent.
      await expect(panel).toContainText("Answered · you · Move them", {
        timeout: 30_000,
      });
    });

    await test.step("a request answered by someone else doesn't turn into the next one", async () => {
      const guide = "Publish the guides";
      for (const action of [guide, "Publish the reference"]) {
        const asked = { task_id, space_id: space.id, action, values: [] };
        toolRecord(await toolWrite(laptop, "ask_approval", { ...asked, to }));
      }
      const elsewhere = await session.page.context().newPage();
      await taskPage.openLive(org.slug, space.slug, key);
      await elsewhere.goto(session.page.url());
      const panel = await openBarRequest(session.page, guide);
      const otherPanel = await openBarRequest(elsewhere, guide);
      await otherPanel
        .getByRole("button", { name: "Approve", exact: true })
        .click();
      await expect(panel).toContainText("Approved · you");
      await expect(panel).not.toContainText("Publish the reference");
      await elsewhere.close();
    });
  } else {
    await record(3);
  }

  await test.step("the agent goes on past twenty checkpoints and finishes", async () => {
    for (let number = 4; number <= 21; number += 1) await record(number);
    toolRecord(
      await toolWrite(laptop, "finish_task", {
        task_id,
        result: { headline: "Docs moved." },
        state: "done",
      }),
    );
  });

  if (!pages) {
    await test.step("the unreleased task page shows the link notice", async () => {
      await taskPage.open(org.slug, space.slug, key);
      await expectLinkNotice(session.page);
    });
    return;
  }

  await test.step("the person reads the task's history on its page", async () => {
    await taskPage.open(org.slug, space.slug, key);
    await taskPage.expectTitle("Migrate the docs");
    await taskPage.expectState("Done");
    await taskPage.openHistory("Migrate the docs", 21);
    await taskPage.expectCurrentChapter("Moved checkpoint 20");
    await expect(taskPage.chapter("Moved checkpoint 21")).toHaveCount(0);
    await taskPage.nextChapter();
    await taskPage.expectCurrentChapter("Moved checkpoint 21");
  });

  if (live) {
    await test.step("the person reads the finished run as a whole", async () => {
      await taskPage.openLive(org.slug, space.slug, key);
      await taskPage.expectWholeOutline([
        ...Array.from(
          { length: 19 },
          (_, index) => `Moved checkpoint ${String(21 - index)}`,
        ),
        "Moved the reference",
        "Moved the guides",
        "Starting",
      ]);
    });
  }
});
