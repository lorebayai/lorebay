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
} from "../flows";

test("smoke: discovery, sign-in, a space, a task and an MCP call", async ({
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
  const session = await test.step("signs in on the page and the CLI", () =>
    signIn(org, person));

  const space = await test.step("creates a space", () =>
    spaceWith(session, `Smoke ${person.username}`));

  const task =
    await test.step("reaches MCP at a namespace address", async () => {
      const agent = await connect(org, person, "Smoke agent");
      await joinSpace(session, agent, space, "Smoke agent");
      const created = toolRecord<{
        key: string;
        task_id: string;
        short_link: string | null;
      }>(
        await toolWrite(agent, "start_task", {
          space_id: space.id,
          title: "Check the server",
        }),
      );
      const child = toolRecord<{ parent: { task_id: string; key: string } }>(
        await toolWrite(agent, "create_task", {
          space_id: space.id,
          parent: created.task_id,
          title: "Queue a later check",
        }),
      );
      expect(child.parent).toEqual({
        task_id: created.task_id,
        key: created.key,
        short_link: created.short_link,
      });
      const read = toolRecord(
        await agent.call("get_task", { task_id: created.task_id }),
      );
      expect(read).toMatchObject({
        title: "Check the server",
        state: "working",
        holder: "Smoke agent",
      });
      return created;
    });

  await test.step("the person reads the agent's task", async () => {
    const read = cliRecord(
      await session.cli.run("task", "show", task.key, "--space", space.slug),
    );
    expect(read).toMatchObject({
      task_id: task.task_id,
      state: "working",
      agent_name: "Smoke agent",
    });
  });
});
