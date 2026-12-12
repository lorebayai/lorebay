import { expect, test } from "../fixtures";
import {
  cliRecord,
  cliRefusal,
  onlyProposal,
  personAt,
  spaceWith,
  toolRecord,
  type EntryRecord,
  type RequestRecord,
} from "../flows";

test("core/spaces/knowledge: Decide a Knowledge proposal from another party", async ({
  target,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(3);
  const owner = personAt(org, 0);
  const contributor = personAt(org, 1);
  const admin = personAt(org, 2);
  const owners = await signIn(org, owner);
  const contributors = await signIn(org, contributor);
  const admins = await signIn(org, admin);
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
  const original = "# Rota\n\nMonday: Ana";
  const entry = cliRecord<EntryRecord>(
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
  );
  const agent = await connect(org, contributor, "Scheduler");
  const { task_id } = toolRecord<{ task_id: string }>(
    await agent.call("create_task", {
      space_id: space.id,
      title: "Plan the rota",
      planned: false,
    }),
  );
  const ask = async (content: string) =>
    toolRecord<RequestRecord>(
      await agent.call("create_request", {
        task_id,
        action: "change",
        target_entry_id: entry.id,
        content,
      }),
    );
  const show = async () =>
    cliRecord<EntryRecord>(
      await owners.cli.run(
        "knowledge",
        "show",
        entry.key,
        "--space",
        space.slug,
      ),
    );

  await test.step("the requester's own person can't approve, and an admin can", async () => {
    const proposal = onlyProposal(
      await ask("# Rota\n\nMonday: Ana\nTuesday: Ben"),
    );
    const decide = [
      "request",
      "approve",
      proposal.id,
      "--revision",
      "1",
      "--space",
      space.slug,
    ];
    cliRefusal(await contributors.cli.run(...decide));
    cliRecord(await admins.cli.run(...decide));
    expect(await show()).toMatchObject({
      version: 2,
      content: "# Rota\n\nMonday: Ana\nTuesday: Ben",
    });
  });

  await test.step("an admin declines a request with a reason", async () => {
    const request = await ask("# Rota\n\nEveryone: Ana");
    const proposal = onlyProposal(request);
    cliRecord(
      await admins.cli.run(
        "request",
        "reject",
        proposal.id,
        "--reason",
        "Ana needs a break",
        "--revision",
        "1",
        "--space",
        space.slug,
      ),
    );
    const decided = cliRecord<RequestRecord>(
      await owners.cli.run(
        "request",
        "show",
        request.key,
        "--space",
        space.slug,
      ),
    );
    expect(onlyProposal(decided)).toMatchObject({
      status: "rejected",
      reject_reason: "Ana needs a break",
    });
  });

  await test.step("a change over a version it didn't read is refused, and an earlier version comes back", async () => {
    cliRecord(
      await owners.cli.run(
        "knowledge",
        "change",
        entry.key,
        "--space",
        space.slug,
        "--version",
        "2",
        "--content",
        "# Rota\n\nMonday: Cy",
      ),
    );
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
    expect(await show()).toMatchObject({ version: 4, content: original });
  });
});
