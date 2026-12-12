import { test } from "../fixtures";
import {
  cliRecord,
  cliRefusal,
  personAt,
  spaceWith,
  toolRefusal,
} from "../flows";
import { SignInPage } from "../pages/sign-in";

test("core/spaces/spaces: Give each person the right Space role", async ({
  target,
  browser,
  discovery,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(2);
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
  const space = await spaceWith(owners, `Roles ${owner.username}`, [
    [member, "viewer"],
  ]);
  const planned = cliRecord<{ task_id: string }>(
    await owners.cli.run(
      "task",
      "plan",
      "--title",
      "Review the roles",
      "--space",
      space.slug,
    ),
  );
  const reviewer = await connect(org, member, "Reviewer");
  const setRole = async (role: string) =>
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
  const plan = () =>
    members.cli.run(
      "task",
      "plan",
      "--title",
      "Check the access",
      "--space",
      space.slug,
    );
  const write = () =>
    members.cli.run(
      "knowledge",
      "create",
      "access.md",
      "--space",
      space.slug,
      "--summary",
      "Access",
      "--content",
      "# Access",
    );

  await test.step("a viewer reads the space but can't plan or claim", async () => {
    cliRecord(await members.cli.run("space", "show", space.slug));
    cliRefusal(await plan());
    toolRefusal(
      await reviewer.call("claim_task", { task_id: planned.task_id }),
    );
  });

  await test.step("a contributor plans, and only an admin writes Knowledge", async () => {
    await setRole("contributor");
    cliRecord(await plan());
    cliRefusal(await write());
    await setRole("admin");
    cliRecord(await write());
  });

  await test.step("a removed person can't reach the space", async () => {
    cliRecord(
      await owners.cli.run(
        "member",
        "remove",
        member.username,
        "--space",
        space.slug,
      ),
    );
    cliRefusal(await members.cli.run("space", "show", space.slug));
    cliRefusal(await plan());
  });
});
