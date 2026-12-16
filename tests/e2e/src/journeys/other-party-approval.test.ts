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
} from "../flows";

test("core/spaces/knowledge: Decide a Knowledge proposal from another party", async ({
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
  ) {
    return;
  }

  const owner = personAt(org, 0);
  const contributor = personAt(org, 1);
  const admin = personAt(org, 2);
  const owners = await signIn(org, owner);
  const contributors = await signIn(org, contributor);
  const admins = await signIn(org, admin);

  const space = await test.step("the owner sets the Space roles", async () => {
    const space = await spaceWith(owners, `Rota ${owner.username}`, [
      [contributor, "contributor"],
      [admin, "viewer"],
    ]);
    cliRecord(
      await owners.cli.run(
        "member",
        "change",
        admin.username,
        "--role",
        "admin",
        "--space",
        space.slug,
      ),
    );
    return space;
  });
  const original = "# Rota\n\nMonday: Ana";
  const approved = "# Rota\n\nMonday: Ana\nTuesday: Ben";
  const changed = "# Rota\n\nMonday: Cy";
  const entry = await test.step("the owner publishes the rota", () =>
    createEntry(owners, space, "team/rota.md", "Rota", original));
  const { scheduler, task_id } =
    await test.step("Scheduler starts planning the rota", async () => {
      const scheduler = await connect(org, contributor, "Scheduler");
      await joinSpace(contributors, scheduler, space, "Scheduler");
      const { task_id } = toolRecord<{ task_id: string }>(
        await toolWrite(scheduler, "create_task", {
          space_id: space.id,
          title: "Plan the rota",
        }),
      );
      return { scheduler, task_id };
    });
  const proposal = await test.step("Scheduler proposes a change", async () =>
    onlyProposal(
      await proposeEntryChange(
        scheduler,
        task_id,
        entry.id,
        entry.version,
        approved,
      ),
    ));

  // TODO(#660): Bind the decision to the version read and exercise the decline reason choices.
  await test.step("the proposer's own person can't approve it, and an admin can", async () => {
    const decide = [
      "knowledge",
      "approve",
      proposal.id,
      "--revision",
      String(proposal.revision),
      "--space",
      space.slug,
    ];
    cliRefusal(await contributors.cli.run(...decide));
    expect(await showEntry(owners, space, entry.key)).toMatchObject({
      version: 1,
      content: original,
    });
    cliRecord(await admins.cli.run(...decide));
    expect(await showEntry(owners, space, entry.key)).toMatchObject({
      version: 2,
      content: approved,
    });
  });

  await test.step("an admin declines one", async () => {
    const proposal = onlyProposal(
      await proposeEntryChange(
        scheduler,
        task_id,
        entry.id,
        (await showEntry(owners, space, entry.key)).version,
        "# Rota\n\nEveryone: Ana",
      ),
    );
    cliRecord(
      await admins.cli.run(
        "knowledge",
        "decline",
        proposal.id,
        "--reason",
        "Ana needs a break",
        "--revision",
        String(proposal.revision),
        "--space",
        space.slug,
      ),
    );
    expect(await showEntry(owners, space, entry.key)).toMatchObject({
      version: 2,
      content: approved,
    });
  });

  await test.step("a lead's change names the version it replaces, and an earlier version comes back", async () => {
    const change = cliRecord<EntryRecord>(
      await owners.cli.run(
        "knowledge",
        "edit",
        entry.key,
        "--space",
        space.slug,
        "--version",
        "2",
        "--content",
        changed,
      ),
    );
    expect(change).toMatchObject({ version: 3, content: changed });
    cliRefusal(
      await owners.cli.run(
        "knowledge",
        "edit",
        entry.key,
        "--space",
        space.slug,
        "--version",
        "2",
        "--content",
        "# Rota\n\nMonday: Di",
      ),
    );
    expect(await showEntry(owners, space, entry.key)).toMatchObject({
      version: 3,
      content: changed,
    });
    cliRecord(
      await owners.cli.run(
        "knowledge",
        "restore",
        entry.key,
        "--space",
        space.slug,
        "--version",
        "1",
      ),
    );
    expect(await showEntry(owners, space, entry.key)).toMatchObject({
      version: 4,
      content: original,
    });
  });
});
