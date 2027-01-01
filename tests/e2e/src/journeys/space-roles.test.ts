import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliItems,
  cliRecord,
  cliRefusal,
  confirmCli,
  createEntry,
  joinSpace,
  needsWithRefusals,
  personAt,
  showEntry,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
} from "../flows";
import { Shell } from "../pages/shell";
import { SpaceMembersPage } from "../pages/space-members";

interface GoalView {
  readonly id: string;
  readonly key: string;
  readonly title: string;
  readonly owner: { readonly id: string; readonly name: string };
  readonly pursuer: { readonly agent: { readonly name: string } } | null;
}

interface MemberItem {
  readonly person: {
    readonly id: string;
    readonly username: string;
    readonly name: string;
  };
  readonly role: string;
}

test("core/spaces/spaces: Refuse writes for a viewer and reads after removal", async ({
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

  const owner = await signIn(org, personAt(org, 0));
  const person = personAt(org, 1);
  const viewer = await signIn(org, person);
  const space = await spaceWith(owner, `Access ${person.username}`, [
    [person, "viewer"],
  ]);
  const entry = await createEntry(
    owner,
    space,
    "release.md",
    "Release checklist",
    "# Check the release",
  );
  const read = () =>
    viewer.cli.run("knowledge", "show", entry.key, "--space", space.slug);

  await test.step("a viewer reads Knowledge and cannot write it", async () => {
    expect(await showEntry(viewer, space, entry.key)).toMatchObject({
      content: entry.content,
    });
    cliRefusal(
      await viewer.cli.run(
        "knowledge",
        "write",
        "notes.md",
        "--space",
        space.slug,
        "--summary",
        "Release notes",
        "--content",
        "# Release notes",
      ),
    );
  });

  await test.step("the same read is refused after the owner removes the viewer", async () => {
    await confirmCli(
      owner,
      "member",
      "remove",
      person.username,
      "--space",
      space.slug,
    );
    cliRefusal(await read());
  });
});

test("web/spaces/spaces: Confirm making a person a Viewer with released and passing goals", async ({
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
      "surface.space_pages",
      ...agentNeeds,
    ))
  ) {
    return;
  }

  const web = org.web ?? discovery.bases.web;

  const ownerPerson = personAt(org, 0);
  const memberPerson = personAt(org, 1);
  const owner = await signIn(org, ownerPerson);
  const contributor = await signIn(org, memberPerson);
  const space = await spaceWith(owner, `Viewer ${memberPerson.username}`, [
    [memberPerson, "contributor"],
  ]);
  const agent = await connect(org, memberPerson, "Planner");
  await joinSpace(contributor, agent, space, "Planner");

  const goal = cliRecord<GoalView>(
    await contributor.cli.run(
      "goal",
      "set",
      "--outcome",
      "Partner launch checklist",
      "--check",
      "Checklist is live",
      "--due",
      "2099-12-31",
      "--space",
      space.slug,
    ),
  );
  toolRecord(await toolWrite(agent, "pursue_goal", { goal_id: goal.id }));

  const roster = cliItems<MemberItem>(
    await owner.cli.run("member", "list", "--space", space.slug),
  );
  const ownerMember = roster.find(
    (item) => item.person.username === ownerPerson.username,
  )?.person;
  const targetMember = roster.find(
    (item) => item.person.username === memberPerson.username,
  )?.person;
  if (!ownerMember || !targetMember) {
    throw new Error("Expected owner and contributor in member list.");
  }

  const showGoal = async () =>
    cliRecord<GoalView>(
      await owner.cli.run("goal", "show", goal.key, "--space", space.slug),
    );
  const roleOf = async (username: string) =>
    cliItems<MemberItem>(
      await owner.cli.run("member", "list", "--space", space.slug),
    ).find((item) => item.person.username === username)?.role;

  const members = new SpaceMembersPage(owner.page, web);

  await test.step("on a computer, cancelling keeps the role, pursuit and owner", async () => {
    await members.open(org.slug, space.slug);
    await members.openMember(targetMember.id, targetMember.name);
    await members.chooseRole(targetMember.name, "Viewer");
    await members.expectViewerDialog(targetMember.name, "Planner", goal.title);
    await owner.page
      .getByRole("alertdialog")
      .getByRole("button", {
        name: "Cancel",
        exact: true,
      })
      .click();
    await expect(owner.page.getByRole("alertdialog")).toHaveCount(0);
    expect(await roleOf(targetMember.username)).toBe("contributor");
    const kept = await showGoal();
    expect(kept.owner.id).toBe(targetMember.id);
    expect(kept.pursuer?.agent.name).toContain("Planner");
  });

  await test.step("on a phone, confirming applies the server preview", async () => {
    await new Shell(owner.page, web).usePhone();
    await members.open(org.slug, space.slug);
    await members.openMember(targetMember.id, targetMember.name);
    await members.chooseRole(targetMember.name, "Viewer");
    await members.expectViewerDialog(
      targetMember.name,
      "Planner",
      goal.title,
      true,
    );
    const later = "Partner launch follow-up";
    cliRecord<GoalView>(
      await contributor.cli.run(
        "goal",
        "set",
        "--outcome",
        later,
        "--check",
        "Follow-up is sent",
        "--due",
        "2099-12-31",
        "--space",
        space.slug,
      ),
    );
    await members.expectViewerChanged(later);
    expect(await roleOf(targetMember.username)).toBe("contributor");
    await members.confirmViewer(targetMember.name);
    expect(await roleOf(targetMember.username)).toBe("viewer");
    const changed = await showGoal();
    expect(changed.owner.id).toBe(ownerMember.id);
    expect(changed.pursuer).toBeNull();
  });
});
