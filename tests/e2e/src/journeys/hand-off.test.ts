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
import { expectLinkNotice } from "../pages/notices";
import { TaskPage } from "../pages/tasks";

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
  const survey = "https://survey.example.com/results/october";
  const agent = await connect(org, person, "Writer");
  await joinSpace(session, agent, space, "Writer");
  const resultInput = {
    headline: "Most people want dark mode and search.",
    next: "Top requests across 40 survey responses.",
  };
  const result: TaskResultRecord = {
    headline: "Most people want dark mode and search.",
    deliverables: [
      {
        title: "themes.md",
        summary: "Survey answers by theme",
        agent_name: "Writer",
      },
      {
        title: "October survey results",
        kind: "link",
        link: {
          address: survey,
          title: "October survey results",
        },
        agent_name: "Writer",
      },
    ],
    decisions: [],
    verified: [],
    open: [],
    next: "Top requests across 40 survey responses.",
    confidence: null,
    empty_sections: ["decisions", "verified", "open", "confidence"],
  };
  const { task_id, key } =
    await test.step("the agent drafts a result, then ends its task with a headline", async () => {
      const task = toolRecord<{ task_id: string; key: string }>(
        await toolWrite(agent, "start_task", {
          space_id: space.id,
          title: "Summarize the survey",
        }),
      );
      expect(
        toolRecord<TaskRecord>(
          await toolWrite(agent, "change_task", {
            task_id: task.task_id,
            result: { next: "First draft notes." },
          }),
        ),
      ).toMatchObject({ state: "working", result_version: 0 });
      toolRefusal(
        await toolWrite(agent, "finish_task", {
          task_id: task.task_id,
          state: "done",
        }),
      );
      const themes = "Dark mode: 14\nSearch: 11\n";
      toolRecord(
        await toolWrite(agent, "upload_file", {
          task_id: task.task_id,
          name: "themes.md",
          description: "Survey answers by theme",
          size: Buffer.byteLength(themes),
          content: themes,
          encoding: "utf-8",
        }),
      );
      toolRecord(
        await toolWrite(agent, "link_file", {
          task_id: task.task_id,
          address: survey,
          title: "October survey results",
        }),
      );
      expect(
        toolRecord<TaskRecord>(
          await toolWrite(agent, "finish_task", {
            task_id: task.task_id,
            result: resultInput,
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

  const taskPage = new TaskPage(session.page, org.web ?? discovery.bases.web);
  if (!test.needs("surface.space_pages")) {
    await test.step("the unreleased task page shows the link notice", async () => {
      await taskPage.open(org.slug, space.slug, key);
      await expectLinkNotice(session.page);
    });
  } else {
    await test.step("the person reads the result, its file and its link on the task's page", async () => {
      await taskPage.open(org.slug, space.slug, key);
      await taskPage.expectTitle("Summarize the survey");
      await taskPage.expectState("Delivered");
      await taskPage.expectNextStep(result.next ?? "");
      await taskPage.expectHeadline("Writer", result.headline ?? "");
      await taskPage.openFiles();
      await taskPage.expectFile("themes.md", "Survey answers by theme");
      await taskPage.expectLink("October survey results", survey);
    });
  }

  await test.step("the agent reads the result back", async () => {
    const read = toolRecord<Results>(
      await agent.call("get_task", { task_id, include_results: true }),
    );
    expect(read.results.items).toHaveLength(1);
    expect(read.results.items[0]).toMatchObject({
      version: 1,
      result,
      agent_name: "Writer",
    });
  });
});
