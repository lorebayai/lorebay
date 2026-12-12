import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliRecord,
  cliRefusal,
  needsWithRefusals,
  onlyProposal,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
  type EntryRecord,
  type RequestRecord,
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
    const space = await spaceWith(owners, `Approvals ${owner.username}`, [
      [contributor, "contributor"],
      [admin, "viewer"],
    ]);
    cliRecord(
      await owners.cli.run(
        "member",
        "set-role",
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
  const entry = await test.step("the owner publishes the rota", async () =>
    cliRecord<EntryRecord>(
      await owners.cli.run(
        "knowledge",
        "create",
        "team/rota.md",
        "--space",
        space.slug,
        "--summary",
        "Rota",
        "--content",
        original,
      ),
    ));
  const { scheduler, task_id } =
    await test.step("Scheduler starts planning the rota", async () => {
      const scheduler = await connect(org, contributor, "Scheduler");
      const { task_id } = toolRecord<{ task_id: string }>(
        await toolWrite(scheduler, "create_task", {
          space_id: space.id,
          title: "Plan the rota",
        }),
      );
      return { scheduler, task_id };
    });
  const showEntry = async () =>
    cliRecord<EntryRecord>(
      await owners.cli.run(
        "knowledge",
        "show",
        entry.key,
        "--space",
        space.slug,
      ),
    );

  // TODO(#660): Supply the entry version and an agent rationale when the proposal tool takes them.
  const propose = async (content: string) =>
    onlyProposal(
      toolRecord<RequestRecord>(
        await toolWrite(scheduler, "create_request", {
          task_id,
          action: "change",
          target_entry_id: entry.id,
          content,
        }),
      ),
    );
  const proposal = await test.step("Scheduler proposes a change", () =>
    propose(approved));

  // TODO(#660): Bind the decision to the version read and exercise the decline reason choices.
  await test.step("the proposer's own person can't approve it, and an admin can", async () => {
    const decide = [
      "request",
      "approve",
      proposal.id,
      "--revision",
      String(proposal.revision),
      "--space",
      space.slug,
    ];
    cliRefusal(await contributors.cli.run(...decide));
    expect(await showEntry()).toMatchObject({ version: 1, content: original });
    cliRecord(await admins.cli.run(...decide));
    expect(await showEntry()).toMatchObject({ version: 2, content: approved });
  });

  await test.step("an admin declines one", async () => {
    const proposal = await propose("# Rota\n\nEveryone: Ana");
    cliRecord(
      await admins.cli.run(
        "request",
        "reject",
        proposal.id,
        "--reason",
        "Ana needs a break",
        "--revision",
        String(proposal.revision),
        "--space",
        space.slug,
      ),
    );
    expect(await showEntry()).toMatchObject({ version: 2, content: approved });
  });

  await test.step("a lead's change names the version it replaces, and an earlier version comes back", async () => {
    const change = cliRecord<EntryRecord>(
      await owners.cli.run(
        "knowledge",
        "change",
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
        "change",
        entry.key,
        "--space",
        space.slug,
        "--version",
        "2",
        "--content",
        "# Rota\n\nMonday: Di",
      ),
    );
    expect(await showEntry()).toMatchObject({ version: 3, content: changed });
    cliRecord(
      await owners.cli.run(
        "knowledge",
        "rollback",
        entry.key,
        "1",
        "--space",
        space.slug,
        "--version",
        "3",
      ),
    );
    expect(await showEntry()).toMatchObject({ version: 4, content: original });
  });
});
