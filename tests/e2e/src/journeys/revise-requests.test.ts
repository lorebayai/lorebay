import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliRecord,
  cliRefusal,
  createEntry,
  joinSpace,
  needsWithRefusals,
  onlyProposal,
  personAt,
  proposeEntryChange,
  showEntry,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
  type EntryRecord,
  type RequestRecord,
} from "../flows";

interface Revised extends RequestRecord {
  readonly was_outdated: boolean;
}

test("core/spaces/knowledge: Propose a change to Knowledge", async ({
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

  const owner = personAt(org, 0);
  const teammate = personAt(org, 1);
  const owners = await signIn(org, owner);
  const teammates = await signIn(org, teammate);
  const space =
    await test.step("the owner adds a contributor to the Space", () =>
      spaceWith(owners, `Proposals ${owner.username}`, [
        [teammate, "contributor"],
      ]));
  const original = "# Onboarding\n\nRead the README.";
  const entry =
    await test.step("the owner publishes the onboarding guide", () =>
      createEntry(
        owners,
        space,
        "guides/onboarding.md",
        "Onboarding",
        original,
      ));
  const { editor, task_id } =
    await test.step("Editor starts refreshing onboarding", async () => {
      const editor = await connect(org, owner, "Editor");
      await joinSpace(owners, editor, space, "Editor");
      const { task_id } = toolRecord<{ task_id: string }>(
        await toolWrite(editor, "create_task", {
          space_id: space.id,
          title: "Refresh onboarding",
        }),
      );
      return { editor, task_id };
    });
  const request = await test.step("Editor proposes a change", async () => {
    const request = await proposeEntryChange(
      editor,
      task_id,
      entry.id,
      entry.version,
      "# Onboarding\n\nRead the README, then the guide.",
    );
    expect(await showEntry(owners, space, entry.key)).toMatchObject({
      version: 1,
      content: original,
    });
    return request;
  });
  const proposal = onlyProposal(request);
  const readRevision = async () =>
    onlyProposal(
      cliRecord<RequestRecord>(
        await owners.cli.run(
          "request",
          "show",
          request.key,
          "--space",
          space.slug,
        ),
      ),
    ).revision;
  // TODO(#660): Bind the approval to the version read.
  const approve = (revision: number) =>
    owners.cli.run(
      "knowledge",
      "approve",
      proposal.id,
      "--revision",
      String(revision),
      "--space",
      space.slug,
    );

  await test.step("the agent's sponsor can't revise it", async () => {
    const revision = await readRevision();
    cliRefusal(
      await owners.cli.run(
        "request",
        "revise",
        request.key,
        "--space",
        space.slug,
        "--proposal-id",
        proposal.id,
        "--content",
        "Sponsor edit",
      ),
    );
    expect(await readRevision()).toBe(revision);
  });
  await test.step("another party can't revise it", async () => {
    const revision = await readRevision();
    cliRefusal(
      await teammates.cli.run(
        "request",
        "revise",
        request.key,
        "--space",
        space.slug,
        "--proposal-id",
        proposal.id,
        "--content",
        "# Onboarding\n\nAsk Ben.",
      ),
    );
    expect(await readRevision()).toBe(revision);
  });

  const proposed =
    "# Onboarding\n\nRead the README, the setup guide and the glossary.";
  await test.step("the agent revises it", async () => {
    const revised = toolRecord<Revised>(
      await toolWrite(editor, "revise_request", {
        request_id: request.id,
        proposal_id: proposal.id,
        content: proposed,
      }),
    );
    expect(revised.was_outdated).toBe(false);
  });

  // TODO(#660): Cover automatic rebase when a published change leaves the proposal applicable.
  await test.step("a lead's conflicting change outdates it", async () => {
    const changed = "# Onboarding\n\nRead the README first.";
    const change = cliRecord<EntryRecord>(
      await owners.cli.run(
        "knowledge",
        "edit",
        entry.key,
        "--space",
        space.slug,
        "--version",
        "1",
        "--content",
        changed,
      ),
    );
    expect(change.version).toBe(2);
    cliRefusal(await approve(await readRevision()));
    expect(await showEntry(owners, space, entry.key)).toMatchObject({
      version: 2,
      content: changed,
    });
  });

  await test.step("the agent brings it up to date, and only its latest revision is approved", async () => {
    const stale = await readRevision();
    const refreshed = toolRecord<Revised>(
      await toolWrite(editor, "revise_request", {
        request_id: request.id,
        proposal_id: proposal.id,
      }),
    );
    expect(refreshed.was_outdated).toBe(true);
    cliRefusal(await approve(stale));
    cliRecord(await approve(await readRevision()));
    expect(await showEntry(owners, space, entry.key)).toMatchObject({
      version: 3,
      content: proposed,
    });
  });
});
