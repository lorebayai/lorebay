import { at } from "../address";
import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliRecord,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
} from "../flows";
import { CliCodePage } from "../pages/cli-code";
import { SignInPage } from "../pages/sign-in";

test("smoke: discovery, sign-in, a space, a task and an MCP call", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const missing =
    await test.step("reads gates from discovery capabilities", () =>
      ([...signInNeeds, "surface.web_api", ...agentNeeds] as const).filter(
        (capability) => !test.needs(capability),
      ));

  const org = await target.makeOrg(1);
  const person = personAt(org, 0);
  if (missing.length > 0) {
    const { api, mcp, web } = discovery.bases;
    const post = {
      method: "POST",
      credentials: "omit",
      redirect: "manual",
    } as const;
    if (missing.includes("surface.mcp")) {
      await test.step("the unreleased MCP surface refuses a call", async () => {
        expect((await fetch(at(mcp, org.slug), post)).status).toBe(501);
      });
    }
    if (missing.includes("surface.web_api")) {
      await test.step("the unreleased Web API refuses a space write", async () => {
        const response = await fetch(
          at(api, `v1/namespaces/${org.slug}/spaces`),
          post,
        );
        expect(response.status).toBe(501);
      });
    }
    if (missing.includes("surface.oauth")) {
      await test.step("the unreleased OAuth surface refuses registration", async () => {
        expect((await fetch(at(api, "oauth/register"), post)).status).toBe(501);
      });
    }
    if (!missing.includes("surface.sign_in")) {
      const signInPage = new SignInPage(page, web);
      if (missing.includes("sign_in_methods.password")) {
        await test.step("the sign-in page omits password sign-in", async () => {
          await signInPage.open();
          await signInPage.expectPasswordUnavailable();
        });
      } else if (missing.includes("surface.cli_sign_in")) {
        await test.step("the unreleased CLI code page shows the link notice", async () => {
          await signInPage.signIn(person.username, person.password);
          const codePage = await page.context().newPage();
          await new CliCodePage(codePage, web).expectUnavailable();
        });
      }
    }
    return;
  }

  const session = await test.step("signs in on the page and the CLI", () =>
    signIn(org, person));

  const space = await test.step("creates a space", () =>
    spaceWith(session, `Smoke ${person.username}`));

  const task =
    await test.step("reaches MCP at a namespace address", async () => {
      const agent = await connect(org, person, "Smoke agent");
      const created = toolRecord<{ key: string; task_id: string }>(
        await toolWrite(agent, "create_task", {
          space_id: space.id,
          title: "Check the server",
        }),
      );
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
