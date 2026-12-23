import { expect, test } from "../fixtures";
import {
  createEntry,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
} from "../flows";
import { KnowledgePage } from "../pages/knowledge";

test("core/spaces/knowledge: Open entries and folders by names with spaces, accents and other scripts", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      "surface.web_api",
    ))
  ) {
    return;
  }
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const space = await spaceWith(session, `Names ${person.username}`, []);
  const knowledge = new KnowledgePage(session.page, discovery.bases.web);
  const open = (path: string) =>
    session.page.goto(
      knowledge.address(org.slug, space.slug, ...path.split("/")).href,
    );

  for (const path of ["HR Policies/Überblick", "假期规定/سياسة العمل"]) {
    await createEntry(session, space, path, "A named entry", `At ${path}.`);
    await open(path);
    await knowledge.expectEntryText(`At ${path}.`);
  }

  await knowledge.openLanding(org.slug, space.slug);
  await knowledge.openFolder("HR Policies", "HR%20Policies");
  await knowledge.openEntry("Überblick", "HR%20Policies/%C3%9Cberblick");
  await knowledge.expectEntryText("At HR Policies/Überblick.");

  await knowledge.moveToNewFolder("Überblick", "🌴 Team Offsite");
  await knowledge.openLanding(org.slug, space.slug);
  await expect(
    session.page.getByRole("link", { name: /^🌴 Team Offsite/u }).first(),
  ).toBeVisible();
});
