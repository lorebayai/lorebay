import { expect, test } from "../fixtures";
import { cliRecord, personAt, spaceWith, toolRecord } from "../flows";

test("smoke: discovery, sign-in, a space, a task and an MCP call", async ({
  target,
  signIn,
  connect,
}) => {
  await test.step("reads gates from discovery capabilities", () => {
    // The smoke proves a server can do the work; where it can't, it fails rather than taking an absent branch.
    for (const capability of [
      "surface.cli_sign_in",
      "surface.web_api",
      "surface.mcp",
    ] as const) {
      expect(test.needs(capability)).toBe(true);
    }
  });

  const org = await target.makeOrg(1);
  const person = personAt(org, 0);
  const session = await test.step("signs in on the page and the CLI", () =>
    signIn(org, person));

  const space = await test.step("creates a space", () =>
    spaceWith(session, `Smoke ${person.username}`));

  const task = await test.step("plans a task", async () =>
    cliRecord<{ key: string; task_id: string }>(
      await session.cli.run(
        "task",
        "plan",
        "--title",
        "Check the server",
        "--space",
        space.slug,
      ),
    ));
  expect(task.key).toBe("T-1");

  await test.step("reaches MCP at a namespace address", async () => {
    const agent = await connect(org, person, "Smoke agent");
    const read = toolRecord<{ title: string; state: string; planner: string }>(
      await agent.call("get_task", { task_id: task.task_id }),
    );
    expect(read).toMatchObject({
      title: "Check the server",
      state: "planned",
      planner: person.username,
    });
  });
});
