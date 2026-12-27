import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { makePersonalToken } from "../personal-token";

import { cliFor } from "../cli";
import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliItems,
  cliRecord,
  joinSpace,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
} from "../flows";

interface PersonalContextView {
  readonly revision: string;
  readonly text: string | null;
  readonly disclosure: string;
}

test("core/cli/cli: Read Personal context from a person's own sign-in, refuse an agent clearing it, and refuse a personal token", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(1);
  const surfaces = { discovery, page, org };
  if (!(await needsWithRefusals(surfaces, ...signInNeeds, "surface.web_api"))) {
    return;
  }

  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const space = await spaceWith(session, `CliContext ${person.username}`);

  const current =
    await test.step("read and save Personal context from the person's own sign-in", async () => {
      const empty = cliRecord<PersonalContextView>(
        await session.cli.run("context", "show", "--space", space.slug),
      );
      expect(empty.text).toBeNull();
      expect(empty.disclosure).toContain("Tools that post only to you");

      const saved = cliRecord<{ revision: string; changed: boolean }>(
        await session.cli.run(
          "context",
          "set",
          "--space",
          space.slug,
          "--revision",
          empty.revision,
          "--text",
          "Own sign-in preference",
        ),
      );
      expect(saved.changed).toBe(true);

      const read = cliRecord<PersonalContextView>(
        await session.cli.run("context", "show", "--space", space.slug),
      );
      expect(read.text).toBe("Own sign-in preference");
      expect(read.revision).toBe(saved.revision);
      return read;
    });

  if (await needsWithRefusals(surfaces, ...agentNeeds)) {
    await test.step("an agent trying to clear Personal context from its shell is refused without opening an Approval", async () => {
      const agent = await connect(org, person, "Harbor");
      await joinSpace(session, agent, space, "Harbor");
      const shellDir = await mkdtemp(join(tmpdir(), "lorebay-e2e-agent-"));
      try {
        const env = await agent.shellEnv({
          sessionId: "e2e-agent-shell",
          directory: shellDir,
          certificateFile: target.authority.certificateFile,
        });
        const agentCli = cliFor({
          executable: target.cli,
          home: join(shellDir, "cli-home"),
          certificateFile: target.authority.certificateFile,
          env,
        });
        const refused = await agentCli.run(
          "context",
          "delete",
          "--space",
          space.slug,
          "--revision",
          current.revision,
          "--yes",
        );
        expect(refused.exitCode).toBe(1);
        expect(refused.problem?.code).toBe("caller.person_only");
        expect(
          cliItems(
            await session.cli.run("request", "list", "--space", space.slug),
          ),
        ).toEqual([]);
      } finally {
        await rm(shellDir, { recursive: true, force: true });
      }
    });
  }

  if (!(await needsWithRefusals(surfaces, "surface.tokens"))) {
    return;
  }
  const folder = await mkdtemp(join(tmpdir(), "lorebay-e2e-token-"));
  try {
    const env = await makePersonalToken(
      session,
      org.web ?? discovery.bases.web,
      person,
      "context-reader",
    );
    const script = cliFor({
      executable: target.cli,
      home: join(folder, "cli"),
      certificateFile: target.authority.certificateFile,
      env,
    });
    const refused = await script.run("context", "show", "--space", space.slug);
    expect(refused.exitCode).toBe(1);
    expect(refused.problem?.code).toBe("token.personal_context_not_allowed");
  } finally {
    await rm(folder, { recursive: true, force: true });
  }
});
