import { at } from "../address";
import { expect, test } from "../fixtures";
import {
  cliRecord,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
} from "../flows";
import { expectLinkNotice } from "../pages/notices";

test("web/spaces/spaces: Find and restore an archived space from the directory", async ({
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
  )
    return;

  const owner = await signIn(org, personAt(org, 0));
  const name = "Launch checklist";
  const space = await spaceWith(owner, name);
  cliRecord(await owner.cli.run("space", "archive", space.id, "--yes"));

  const web = org.web ?? discovery.bases.web;
  await owner.page.goto(at(web, org.slug).href);
  if (!test.needs("surface.namespace_page")) {
    await expectLinkNotice(owner.page);
    return;
  }
  const select = (name: string) =>
    owner.page.getByRole("combobox", { name, exact: true });
  await select("All visibility").click();
  await owner.page
    .getByRole("option", { name: "Archived", exact: true })
    .click();
  await expect(owner.page).toHaveURL(/visibility=archived/u);
  await owner.page.reload();
  await expect(select("Archived visibility")).toBeVisible();
  await owner.page.getByRole("searchbox", { name: "Search spaces" }).fill(name);
  const row = () =>
    owner.page.getByRole(
      test.needs("surface.space_pages") ? "link" : "button",
      { name: new RegExp(name) },
    );
  await row().click();

  const record = owner.page.getByRole("dialog", { name });
  await expect(record.getByText("Archived by")).toBeVisible();
  const openSpace = record.getByRole("link", { name: "Open space" });
  if (test.needs("surface.space_pages")) {
    const directory = owner.page.url();
    await openSpace.click();
    await expect(
      owner.page.getByRole("link", { name: "Overview", exact: true }).first(),
    ).toBeVisible();
    if (test.needs("surface.space_settings")) {
      await expect(
        owner.page.getByRole("link", { name: "Settings", exact: true }).first(),
      ).toBeVisible();
    }
    await owner.page.goto(directory);
    await row().click();
  } else {
    await expect(openSpace).toHaveCount(0);
  }
  if (!test.needs("surface.space_settings")) {
    await expect(record.getByRole("button", { name: "Restore" })).toHaveCount(
      0,
    );
    return;
  }
  await record.getByRole("button", { name: "Restore", exact: true }).click();
  await expect(record).toBeHidden();
  await select("Archived visibility").click();
  await owner.page
    .getByRole("option", { name: "All visibility", exact: true })
    .click();
  await expect(row()).toBeVisible();
});

test("web/spaces/spaces: Read Members and restore the space from its archive banner", async ({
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
  )
    return;

  const owner = await signIn(org, personAt(org, 0));
  const space = await spaceWith(owner, "Planning notes", [
    [personAt(org, 1), "contributor"],
  ]);
  cliRecord(await owner.cli.run("space", "archive", space.id, "--yes"));
  const web = org.web ?? discovery.bases.web;
  const spacePath = `${org.slug}/${space.slug}`;
  await owner.page.goto(at(web, `${spacePath}/members`).href);
  if (!test.needs("surface.space_pages")) {
    await expectLinkNotice(owner.page);
    if (test.needs("surface.space_settings")) {
      await owner.page.goto(at(web, `${spacePath}/settings`).href);
      await expect(owner.page.getByText(/^Archived by /u)).toBeVisible();
      await owner.page
        .getByRole("button", { name: "Restore", exact: true })
        .click();
      await expect(owner.page.getByText(/^Archived by /u)).toHaveCount(0);
    }
    return;
  }

  const archived = owner.page.getByText(/^Archived by /u);
  const addPeople = owner.page.getByRole("button", { name: "Add people" });
  await expect(archived).toBeVisible();
  await expect(addPeople).toHaveCount(0);
  if (!test.needs("surface.space_settings")) return;
  await owner.page
    .getByRole("button", { name: "Restore", exact: true })
    .click();
  await expect(archived).toHaveCount(0);
  await expect(addPeople).toBeVisible();
});
