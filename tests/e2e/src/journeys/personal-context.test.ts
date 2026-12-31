import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { cliFor } from "../cli";
import { makePersonalToken } from "../personal-token";
import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliItems,
  cliRecord,
  cliRefusal,
  joinSpace,
  needsWithRefusals,
  onlyProposal,
  personAt,
  showEntry,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolRefusal,
  toolWrite,
  type RequestRecord,
} from "../flows";

interface PersonalContextView {
  readonly revision: string;
  readonly text: string | null;
  readonly approved_by: { readonly id: string; readonly name: string } | null;
  readonly disclosure: string;
  readonly proposals?: readonly {
    readonly id: string;
    readonly text: string;
  }[];
}

interface ProposalReply {
  readonly revision: string;
  readonly proposal: { readonly id: string; readonly text: string };
}

test("core/spaces/knowledge: Save on request and on agreement in chat through MCP, check the text with a second tool, leave a suggestion pending, try another, decline and approve from the CLI, race a stale edit and clear the text", async ({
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
  const space = await spaceWith(session, `Context ${person.username}`);
  const notebook = await connect(org, person, "Notebook");
  await joinSpace(session, notebook, space, "Notebook");

  const saved =
    await test.step("save on request in chat through MCP", async () => {
      const initial = toolRecord<PersonalContextView>(
        await notebook.call("get_personal_context", { space_id: space.id }),
      );
      expect(initial.text).toBeNull();
      const firstText = "Prefer concise answers.\nUse metric units.";
      const written = toolRecord<{ revision: string; changed: boolean }>(
        await toolWrite(notebook, "set_personal_context", {
          space_id: space.id,
          revision: initial.revision,
          text: firstText,
        }),
      );
      expect(written.changed).toBe(true);
      return { revision: written.revision, text: firstText };
    });

  const quill =
    await test.step("check the saved text with a second tool", async () => {
      const second = await connect(org, person, "Quill");
      await joinSpace(session, second, space, "Quill");
      const start = toolRecord<{
        personal_context?: { readonly text: string; readonly revision: string };
      }>(await second.call("get_session_start", { space_id: space.id }));
      expect(start.personal_context).toMatchObject({
        text: saved.text,
        revision: saved.revision,
      });
      const read = toolRecord<PersonalContextView>(
        await second.call("get_personal_context", { space_id: space.id }),
      );
      expect(read).toMatchObject({
        text: saved.text,
        revision: saved.revision,
      });
      return second;
    });

  const approved =
    await test.step("leave a suggestion pending, refuse another, decline and approve from the CLI", async () => {
      const firstProposal = toolRecord<ProposalReply>(
        await toolWrite(notebook, "propose_personal_context", {
          space_id: space.id,
          revision: saved.revision,
          text: "Prefer concise answers.\nUse metric units.\nAsk before running tests.",
        }),
      );
      toolRefusal(
        await toolWrite(quill, "propose_personal_context", {
          space_id: space.id,
          revision: saved.revision,
          text: "Prefer detailed logs.",
        }),
      );
      const pendingShow = cliRecord<PersonalContextView>(
        await session.cli.run("context", "show", "--space", space.slug),
      );
      expect(pendingShow.proposals?.map((item) => item.id)).toEqual([
        firstProposal.proposal.id,
      ]);

      cliRecord(
        await session.cli.run(
          "context",
          "decline",
          firstProposal.proposal.id,
          "--space",
          space.slug,
          "--revision",
          saved.revision,
        ),
      );
      const afterDecline = cliRecord<PersonalContextView>(
        await session.cli.run("context", "show", "--space", space.slug),
      );
      expect(afterDecline.proposals).toEqual([]);
      expect(afterDecline.text).toBe(saved.text);

      const secondText =
        "Prefer concise answers.\nUse metric units.\nInclude file paths.";
      const secondProposal = toolRecord<ProposalReply>(
        await toolWrite(quill, "propose_personal_context", {
          space_id: space.id,
          revision: saved.revision,
          text: secondText,
        }),
      );
      const approvedReply = cliRecord<{ revision: string }>(
        await session.cli.run(
          "context",
          "approve",
          secondProposal.proposal.id,
          "--space",
          space.slug,
          "--revision",
          saved.revision,
        ),
      );
      const afterApprove = cliRecord<PersonalContextView>(
        await session.cli.run("context", "show", "--space", space.slug),
      );
      expect(afterApprove.text).toBe(secondText);
      expect(afterApprove.approved_by).not.toBeNull();
      return { revision: approvedReply.revision, text: secondText };
    });

  const agreed =
    await test.step("save on agreement in chat through MCP", async () => {
      const agreedText = "Prefer concise answers.\nInclude file paths.";
      const proposal = toolRecord<ProposalReply>(
        await toolWrite(notebook, "propose_personal_context", {
          space_id: space.id,
          revision: approved.revision,
          text: agreedText,
        }),
      );
      const savedReply = toolRecord<{ revision: string; changed: boolean }>(
        await toolWrite(notebook, "set_personal_context", {
          space_id: space.id,
          revision: approved.revision,
          proposal_id: proposal.proposal.id,
          text: agreedText,
        }),
      );
      expect(savedReply.changed).toBe(true);
      return { revision: savedReply.revision, text: agreedText };
    });

  await test.step("race a stale edit and clear the text", async () => {
    toolRefusal(
      await toolWrite(quill, "set_personal_context", {
        space_id: space.id,
        revision: approved.revision,
        text: "Stale overwrite",
      }),
    );
    cliRefusal(
      await session.cli.run(
        "context",
        "set",
        "--space",
        space.slug,
        "--revision",
        approved.revision,
        "--text",
        "Stale CLI overwrite",
      ),
    );
    const cancelled = await session.cli.run(
      "context",
      "delete",
      "--space",
      space.slug,
      "--revision",
      agreed.revision,
    );
    expect(cancelled.exitCode).toBe(2);
    expect(cancelled.problem?.code).toBe("cli.cancelled");

    cliRecord(
      await session.cli.run(
        "context",
        "delete",
        "--space",
        space.slug,
        "--revision",
        agreed.revision,
        "--yes",
      ),
    );
    const clearedCli = cliRecord<PersonalContextView>(
      await session.cli.run("context", "show", "--space", space.slug),
    );
    expect(clearedCli.text).toBeNull();
    const clearedMcp = toolRecord<PersonalContextView>(
      await notebook.call("get_personal_context", { space_id: space.id }),
    );
    expect(clearedMcp.text).toBeNull();
  });
});

test("core/spaces/knowledge: Exclude another party, a team bot and a token, lose write access, remove an agent and leave and rejoin", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(2);
  const surfaces = { discovery, page, org };
  if (
    !(await needsWithRefusals(
      surfaces,
      ...signInNeeds,
      "surface.web_api",
      ...agentNeeds,
    ))
  ) {
    return;
  }

  const owner = personAt(org, 0);
  const teammate = personAt(org, 1);
  const owners = await signIn(org, owner);
  const teammates = await signIn(org, teammate);
  const space = await spaceWith(owners, `Isolation ${owner.username}`, [
    [teammate, "contributor"],
  ]);

  const ownerContext =
    await test.step("owner saves private Personal context", async () => {
      const initial = cliRecord<PersonalContextView>(
        await owners.cli.run("context", "show", "--space", space.slug),
      );
      const saved = cliRecord<{ revision: string }>(
        await owners.cli.run(
          "context",
          "set",
          "--space",
          space.slug,
          "--revision",
          initial.revision,
          "--text",
          "Owner private preference",
        ),
      );
      return saved;
    });

  const mateBot =
    await test.step("another party and their tool cannot read or touch owner's context", async () => {
      const mateView = cliRecord<PersonalContextView>(
        await teammates.cli.run("context", "show", "--space", space.slug),
      );
      expect(mateView.text).toBeNull();
      const bot = await connect(org, teammate, "MateBot");
      await joinSpace(teammates, bot, space, "MateBot");
      const botView = toolRecord<PersonalContextView>(
        await bot.call("get_personal_context", { space_id: space.id }),
      );
      expect(botView.text).toBeNull();
      toolRefusal(
        await bot.call("get_personal_context", {
          space_id: space.id,
          person_id: space.id,
        }),
      );
      return bot;
    });

  await test.step("a team bot connected with shared posting is excluded", async () => {
    const teamBot = await connect(org, owner, "TeamBot", "team");
    await joinSpace(owners, teamBot, space, "TeamBot");
    toolRefusal(
      await teamBot.call("get_personal_context", { space_id: space.id }),
    );
    toolRefusal(
      await toolWrite(teamBot, "set_personal_context", {
        space_id: space.id,
        revision: ownerContext.revision,
        text: "Shared bot write",
      }),
    );
    toolRefusal(
      await toolWrite(teamBot, "propose_personal_context", {
        space_id: space.id,
        revision: ownerContext.revision,
        text: "Shared bot proposal",
      }),
    );
  });

  // Token creation can replace the browser session cached by the connect fixture.
  const helper = await connect(org, owner, "Helper");
  if (await needsWithRefusals(surfaces, "surface.tokens")) {
    const folder = await mkdtemp(
      join(tmpdir(), "lorebay-e2e-token-isolation-"),
    );
    try {
      const env = await makePersonalToken(
        owners,
        org.web ?? discovery.bases.web,
        owner,
        "context-isolation",
      );
      const script = cliFor({
        executable: target.cli,
        home: join(folder, "cli"),
        certificateFile: target.authority.certificateFile,
        env,
      });
      for (const command of [
        ["context", "show", "--space", space.slug],
        [
          "context",
          "set",
          "--space",
          space.slug,
          "--revision",
          ownerContext.revision,
          "--text",
          "Script note",
        ],
      ]) {
        const refused = await script.run(...command);
        expect(refused.exitCode).toBe(1);
        expect(refused.problem?.code).toBe(
          "token.personal_context_not_allowed",
        );
      }
      expect(
        cliRecord<PersonalContextView>(
          await owners.cli.run("context", "show", "--space", space.slug),
        ).text,
      ).toBe("Owner private preference");
    } finally {
      await rm(folder, { recursive: true, force: true });
    }
  }

  await test.step("demoted viewer keeps read access and loses write access", async () => {
    const initialMate = toolRecord<PersonalContextView>(
      await mateBot.call("get_personal_context", { space_id: space.id }),
    );
    const savedMate = toolRecord<{ revision: string }>(
      await toolWrite(mateBot, "set_personal_context", {
        space_id: space.id,
        revision: initialMate.revision,
        text: "Teammate private note",
      }),
    );
    cliRecord(
      await owners.cli.run(
        "member",
        "change",
        teammate.username,
        "--role",
        "viewer",
        "--space",
        space.slug,
        "--yes",
      ),
    );
    const viewerCli = cliRecord<PersonalContextView>(
      await teammates.cli.run("context", "show", "--space", space.slug),
    );
    expect(viewerCli.text).toBe("Teammate private note");
    const viewerMcp = toolRecord<PersonalContextView>(
      await mateBot.call("get_personal_context", { space_id: space.id }),
    );
    expect(viewerMcp.text).toBe("Teammate private note");

    cliRefusal(
      await teammates.cli.run(
        "context",
        "set",
        "--space",
        space.slug,
        "--revision",
        savedMate.revision,
        "--text",
        "Blocked viewer write",
      ),
    );
    cliRefusal(
      await teammates.cli.run(
        "context",
        "delete",
        "--space",
        space.slug,
        "--revision",
        savedMate.revision,
        "--yes",
      ),
    );
    toolRefusal(
      await toolWrite(mateBot, "set_personal_context", {
        space_id: space.id,
        revision: savedMate.revision,
        text: "Blocked viewer MCP write",
      }),
    );
    toolRefusal(
      await toolWrite(mateBot, "propose_personal_context", {
        space_id: space.id,
        revision: savedMate.revision,
        text: "Blocked viewer proposal",
      }),
    );
  });

  await test.step("removing an agent cuts off Personal context access", async () => {
    await joinSpace(owners, helper, space, "Helper");
    const readable = toolRecord<PersonalContextView>(
      await helper.call("get_personal_context", { space_id: space.id }),
    );
    expect(readable.text).toBe("Owner private preference");

    const agents = cliItems<{ readonly id: string; readonly name: string }>(
      await owners.cli.run("agent", "list"),
    );
    const helperAgent = agents.find((agent) => agent.name === "Helper");
    if (!helperAgent) throw new Error("Helper agent not found");
    cliRecord(
      await owners.cli.run(
        "agent",
        "remove",
        helperAgent.id,
        "--space",
        space.slug,
        "--yes",
      ),
    );
    toolRefusal(
      await helper.call("get_personal_context", { space_id: space.id }),
    );
  });

  await test.step("leaving erases Personal context and rejoining starts empty", async () => {
    cliRecord(
      await owners.cli.run(
        "member",
        "remove",
        teammate.username,
        "--space",
        space.slug,
        "--yes",
      ),
    );
    cliRefusal(
      await teammates.cli.run("context", "show", "--space", space.slug),
    );
    toolRefusal(
      await mateBot.call("get_personal_context", { space_id: space.id }),
    );
    cliRecord(
      await owners.cli.run(
        "member",
        "add",
        teammate.username,
        "--role",
        "contributor",
        "--space",
        space.slug,
      ),
    );
    const rejoined = cliRecord<PersonalContextView>(
      await teammates.cli.run("context", "show", "--space", space.slug),
    );
    expect(rejoined.text).toBeNull();
  });
});

test("core/spaces/knowledge: Preview, cancel and send a single saved line from the CLI as Contributor and Owner, decide the change and check both copies", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const org = await target.makeOrg(2);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      "surface.web_api",
    ))
  ) {
    return;
  }

  const owner = personAt(org, 0);
  const contributor = personAt(org, 1);
  const owners = await signIn(org, owner);
  const contributors = await signIn(org, contributor);
  const space = await spaceWith(owners, `Share ${owner.username}`, [
    [contributor, "contributor"],
  ]);

  const contribText = "Line 1: check staging.\nLine 2: keep private.";
  const ownerText = "Owner 1: deploy Fridays.\nOwner 2: private note.";

  const contribRev =
    await test.step("contributor and owner save Personal context", async () => {
      const cInit = cliRecord<PersonalContextView>(
        await contributors.cli.run("context", "show", "--space", space.slug),
      );
      const cSaved = cliRecord<{ revision: string }>(
        await contributors.cli.run(
          "context",
          "set",
          "--space",
          space.slug,
          "--revision",
          cInit.revision,
          "--text",
          contribText,
        ),
      );
      const oInit = cliRecord<PersonalContextView>(
        await owners.cli.run("context", "show", "--space", space.slug),
      );
      const oSaved = cliRecord<{ revision: string }>(
        await owners.cli.run(
          "context",
          "set",
          "--space",
          space.slug,
          "--revision",
          oInit.revision,
          "--text",
          ownerText,
        ),
      );
      return { contributor: cSaved.revision, owner: oSaved.revision };
    });

  const contribRequest =
    await test.step("contributor previews, cancels and shares line 1", async () => {
      const plainPreview = await contributors.cli.runPlain(
        "context",
        "propose-knowledge",
        "--lines",
        "1",
        "--path",
        "notes/contrib.md",
        "--summary",
        "Check staging first",
        "--space",
        space.slug,
        "--revision",
        contribRev.contributor,
      );
      expect(plainPreview.exitCode).toBe(2);
      expect(plainPreview.stderr).toContain("Path: notes/contrib.md");
      expect(plainPreview.stderr).toContain("Body:\nLine 1: check staging.");

      const cancelled = await contributors.cli.run(
        "context",
        "propose-knowledge",
        "--lines",
        "1",
        "--path",
        "notes/contrib.md",
        "--summary",
        "Check staging first",
        "--space",
        space.slug,
        "--revision",
        contribRev.contributor,
      );
      expect(cancelled.exitCode).toBe(2);
      expect(cancelled.problem?.code).toBe("cli.cancelled");

      return cliRecord<RequestRecord>(
        await contributors.cli.run(
          "context",
          "propose-knowledge",
          "--lines",
          "1",
          "--path",
          "notes/contrib.md",
          "--summary",
          "Check staging first",
          "--space",
          space.slug,
          "--revision",
          contribRev.contributor,
          "--yes",
        ),
      );
    });

  const ownerRequest =
    await test.step("owner previews, cancels and shares line 1", async () => {
      const cancelled = await owners.cli.run(
        "context",
        "propose-knowledge",
        "--lines",
        "1",
        "--path",
        "notes/owner.md",
        "--summary",
        "Deploy schedule",
        "--space",
        space.slug,
        "--revision",
        contribRev.owner,
      );
      expect(cancelled.exitCode).toBe(2);
      expect(cancelled.problem?.code).toBe("cli.cancelled");

      const sent = await owners.cli.runPlain(
        "context",
        "propose-knowledge",
        "--lines",
        "1",
        "--path",
        "notes/owner.md",
        "--summary",
        "Deploy schedule",
        "--space",
        space.slug,
        "--revision",
        contribRev.owner,
        "--yes",
      );
      expect(sent.exitCode).toBe(0);
      expect(sent.stdout).toContain(
        "Your Personal context is unchanged. Use lorebay context set or delete to remove those lines.",
      );
      const requests = cliItems<RequestRecord & { readonly key: string }>(
        await owners.cli.run("request", "list", "--space", space.slug),
      );
      const found = requests.find((item) => item.id !== contribRequest.id);
      if (!found) throw new Error("Owner share request not found");
      return cliRecord<RequestRecord>(
        await owners.cli.run(
          "request",
          "show",
          found.key,
          "--space",
          space.slug,
        ),
      );
    });

  await test.step("decide both changes and verify Knowledge and Personal context copies", async () => {
    const contribProp = onlyProposal(contribRequest);
    cliRecord(
      await owners.cli.run(
        "knowledge",
        "approve",
        contribProp.id,
        "--hash",
        contribProp.hash,
        "--space",
        space.slug,
      ),
    );
    const ownerProp = onlyProposal(ownerRequest);
    cliRecord(
      await owners.cli.run(
        "knowledge",
        "approve",
        ownerProp.id,
        "--hash",
        ownerProp.hash,
        "--space",
        space.slug,
      ),
    );

    const entries = cliItems<{ readonly path: string; readonly key: string }>(
      await owners.cli.run("knowledge", "list", "notes", "--space", space.slug),
    );
    const contribEntry = entries.find(
      (entry) => entry.path === "notes/contrib.md",
    );
    const ownerEntry = entries.find((entry) => entry.path === "notes/owner.md");
    if (!contribEntry || !ownerEntry) {
      throw new Error("Shared Knowledge entries missing");
    }
    expect(await showEntry(owners, space, contribEntry.key)).toMatchObject({
      content: "Line 1: check staging.",
    });
    expect(await showEntry(owners, space, ownerEntry.key)).toMatchObject({
      content: "Owner 1: deploy Fridays.",
    });

    const contribAfter = cliRecord<PersonalContextView>(
      await contributors.cli.run("context", "show", "--space", space.slug),
    );
    expect(contribAfter.text).toBe(contribText);
    const ownerAfter = cliRecord<PersonalContextView>(
      await owners.cli.run("context", "show", "--space", space.slug),
    );
    expect(ownerAfter.text).toBe(ownerText);
  });
});
