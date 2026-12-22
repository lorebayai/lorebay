import { expect, test } from "../fixtures";
import {
  cliRecord,
  cliRefusal,
  createEntry,
  needsWithRefusals,
  personAt,
  showEntry,
  signInNeeds,
  spaceWith,
} from "../flows";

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
    cliRecord(
      await owner.cli.run(
        "member",
        "remove",
        person.username,
        "--yes",
        "--space",
        space.slug,
      ),
    );
    cliRefusal(await read());
  });
});
