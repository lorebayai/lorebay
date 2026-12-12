import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliRecord,
  cliRefusal,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
  toolRefusal,
  toolWrite,
  type EntryRecord,
  type RequestRecord,
} from "../flows";
import { SignInPage } from "../pages/sign-in";

test("core/spaces/spaces: Give each person the right Space role", async ({
  target,
  browser,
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
  const member = personAt(org, 1);

  await test.step("a wrong password is refused on the sign-in page", async () => {
    const context = await browser.newContext();
    try {
      const signInPage = new SignInPage(
        await context.newPage(),
        discovery.bases.web,
      );
      await signInPage.open();
      await signInPage.submit(owner.username, `${owner.password}-wrong`);
      await signInPage.expectWrongCredentials();
    } finally {
      await context.close();
    }
  });

  const owners = await signIn(org, owner);
  const members = await test.step("the CLI signs in with a device code", () =>
    signIn(org, member));
  const { space, reviewer } =
    await test.step("a viewer joins the Space and connects Reviewer", async () => {
      const space = await spaceWith(owners, `Roles ${owner.username}`, [
        [member, "viewer"],
      ]);
      const reviewer = await connect(org, member, "Reviewer");
      return { space, reviewer };
    });
  const setRole = async (role: "contributor" | "admin") =>
    cliRecord(
      await owners.cli.run(
        "member",
        "set-role",
        member.username,
        "--role",
        role,
        "--space",
        space.slug,
      ),
    );
  const propose = (path: string) =>
    members.cli.run(
      "request",
      "create",
      path,
      "--space",
      space.slug,
      "--summary",
      "Access request",
      "--content",
      "# Access request",
    );
  const createEntry = (path: string) =>
    members.cli.run(
      "knowledge",
      "create",
      path,
      "--space",
      space.slug,
      "--summary",
      "Access",
      "--content",
      "# Access",
    );

  await test.step("a viewer reads but writes nothing", async () => {
    cliRecord(await members.cli.run("space", "show", space.slug));
    cliRefusal(await propose("proposal.md"));
    cliRefusal(await createEntry("notes.md"));
    // TODO(#656): Exercise agent-only task creation once people can no longer plan tasks.
    toolRefusal(
      await toolWrite(reviewer, "create_task", {
        space_id: space.id,
        title: "Check the access",
      }),
    );
  });

  await test.step("a contributor proposes Knowledge", async () => {
    await setRole("contributor");
    // TODO(#660): Use a direct Knowledge write when it opens a proposal for a Contributor.
    const request = cliRecord<RequestRecord>(
      await propose("access-request.md"),
    );
    expect(request.proposals).toHaveLength(1);
  });

  const access =
    await test.step("an admin writes Knowledge directly", async () => {
      await setRole("admin");
      return cliRecord<EntryRecord>(await createEntry("access.md"));
    });

  await test.step("a removed person can't read or write the space", async () => {
    cliRecord(
      await owners.cli.run(
        "member",
        "remove",
        member.username,
        "--space",
        space.slug,
      ),
    );
    // TODO(#566): Check that a removed member can still find the Open Space.
    cliRefusal(
      await members.cli.run(
        "knowledge",
        "show",
        access.key,
        "--space",
        space.slug,
      ),
    );
    cliRefusal(await propose("later.md"));
  });
});
