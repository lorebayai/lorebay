import { at } from "../address";
import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliItems,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
} from "../flows";
import { expectLinkNotice } from "../pages/notices";
import { SpaceMembersPage } from "../pages/space-members";

test("web/spaces/spaces: Copy the join prompt and leave a space from its sidebar", async ({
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
      ...agentNeeds,
      "surface.web_api",
    ))
  )
    return;
  const stays = personAt(org, 0);
  const leaves = personAt(org, 1);
  const owner = await signIn(org, stays);
  const viewer = await signIn(org, leaves);
  const space = await spaceWith(owner, "Partner launch", [[leaves, "viewer"]]);
  const web = org.web ?? discovery.bases.web;
  await viewer.page.goto(at(web, `${org.slug}/${space.slug}`).href);
  if (!test.needs("surface.space_pages")) return expectLinkNotice(viewer.page);

  const roster = cliItems<{ person: { id: string; username: string } }>(
    await owner.cli.run("member", "list", "--space", space.slug),
  );
  const staysMember = roster.find(
    (item) => item.person.username === stays.username,
  )?.person;
  const leavesMember = roster.find(
    (item) => item.person.username === leaves.username,
  )?.person;
  if (!staysMember || !leavesMember) {
    throw new Error("Expected both people in member list.");
  }

  await viewer.page
    .context()
    .grantPermissions(["clipboard-read", "clipboard-write"]);
  await viewer.page.getByRole("button", { name: /Partner launch/u }).click();
  await viewer.page
    .getByRole("menuitem", { name: "Copy prompt", exact: true })
    .click();
  await expect(
    viewer.page.getByRole("heading", { name: /Connect .*Partner launch/u }),
  ).toBeVisible();
  await viewer.page.getByRole("combobox", { name: "Tool" }).click();
  await viewer.page.getByRole("option", { name: "Codex" }).click();
  await viewer.page.getByRole("button", { name: "Copy", exact: true }).click();
  await expect
    .poll(() => viewer.page.evaluate(() => navigator.clipboard.readText()))
    .toContain(`join my space "${space.slug}"`);
  await viewer.page.goto(at(web, `${org.slug}/${space.slug}`).href);

  await viewer.page.getByRole("button", { name: /Partner launch/u }).click();
  await viewer.page.getByRole("menuitem", { name: "Leave" }).click();
  await viewer.page
    .getByRole("alertdialog")
    .getByRole("button", { name: "Leave", exact: true })
    .click();

  await expect(viewer.page).toHaveURL(at(web, org.slug).href);
  const members = new SpaceMembersPage(owner.page, web);
  await members.open(org.slug, space.slug);
  await members.expectMemberListed(staysMember.id);
  await members.expectMemberNotListed(leavesMember.id);
});
