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

interface ContextView {
  readonly revision: string;
  readonly text: string | null;
  readonly proposals: readonly { readonly id: string }[];
}

test("core/cli/cli: Return to an archived space and keep Personal context in hand", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(3);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      "surface.web_api",
      ...agentNeeds,
    ))
  )
    return;

  const owner = personAt(org, 0);
  const writer = personAt(org, 1);
  const viewer = personAt(org, 2);
  const owners = await signIn(org, owner);
  const writers = await signIn(org, writer);
  const viewers = await signIn(org, viewer);
  const space = await spaceWith(owners, `Handover ${owner.username}`, [
    [writer, "contributor"],
    [viewer, "viewer"],
  ]);
  const bot = await connect(org, writer, "Notebook");
  await joinSpace(writers, bot, space, "Notebook");
  const location = ["--space", space.slug];
  const initial = cliRecord<ContextView>(
    await writers.cli.run("context", "show", ...location),
  );
  const text = "Use short sentences.";
  const saved = cliRecord<{ readonly revision: string }>(
    await writers.cli.run(
      "context",
      "set",
      ...location,
      "--revision",
      initial.revision,
      "--text",
      text,
    ),
  );
  const proposal = toolRecord<{ readonly proposal: { readonly id: string } }>(
    await toolWrite(bot, "propose_personal_context", {
      space_id: space.id,
      revision: saved.revision,
      text: "Prefer short sentences and lists.",
    }),
  );

  cliRecord(await owners.cli.run("space", "archive", space.slug, "--yes"));
  const refused = await toolWrite(bot, "set_personal_context", {
    space_id: space.id,
    revision: saved.revision,
    text: "Use examples.",
  });
  expect(refused.isError).toBe(true);
  expect(refused.structuredContent).toMatchObject({ code: "space.archived" });
  const denied = await writers.cli.run(
    "context",
    "set",
    ...location,
    "--revision",
    saved.revision,
    "--text",
    "Use examples.",
  );
  expect(denied.exitCode).toBe(1);
  expect(denied.problem?.code).toBe("space.archived");

  const view = cliRecord<ContextView>(
    await viewers.cli.run("context", "show", ...location),
  );
  const viewerWrite = await viewers.cli.run(
    "context",
    "set",
    ...location,
    "--revision",
    view.revision,
    "--text",
    "Viewer text.",
  );
  expect(viewerWrite.problem?.code).toBe("access.role_not_allowed");

  cliRecord(
    await writers.cli.run(
      "context",
      "decline",
      proposal.proposal.id,
      ...location,
      "--revision",
      saved.revision,
    ),
  );
  const declined = cliRecord<ContextView>(
    await writers.cli.run("context", "show", ...location),
  );
  expect(declined.text).toBe(text);
  expect(declined.proposals).toEqual([]);
  cliRecord(
    await writers.cli.run(
      "context",
      "delete",
      ...location,
      "--revision",
      declined.revision,
      "--yes",
    ),
  );
  expect(
    cliRecord<ContextView>(
      await writers.cli.run("context", "show", ...location),
    ).text,
  ).toBeNull();
});
