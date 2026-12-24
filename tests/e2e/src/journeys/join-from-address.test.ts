import { expect, test } from "../fixtures";
import {
  createEntry,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
} from "../flows";
import { KnowledgePage } from "../pages/knowledge";

test("web/spaces/spaces: Follow a shared address into an Open space, join it and read what it names", async ({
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
      "surface.namespace_page",
      "surface.space_pages",
    ))
  ) {
    return;
  }
  const owner = await signIn(org, personAt(org, 0));
  const person = personAt(org, 1);
  const member = await signIn(org, person);
  const space = await spaceWith(owner, `Releases ${person.username}`);
  await createEntry(owner, space, "release.md", "Release", "Tag, then ship.");
  const knowledge = new KnowledgePage(
    member.page,
    org.web ?? discovery.bases.web,
  );

  await member.page.goto(
    knowledge.address(org.slug, space.slug, "release.md").href,
  );
  await expect(member.page.getByText("You can join this space.")).toBeVisible();
  await expect(member.page.getByText("Tag, then ship.")).toHaveCount(0);
  await member.page.getByRole("button", { name: /^Join /u }).click();

  await knowledge.expectEntryText("Tag, then ship.");
});
