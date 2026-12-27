import { at } from "../address";
import { expect, test } from "../fixtures";
import {
  createEntry,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
} from "../flows";
import { KnowledgePage } from "../pages/knowledge";
import { expectLinkNotice } from "../pages/notices";

test("core/spaces/knowledge: Typed text stays in the editor when its space is archived and restored", async ({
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

  const owner = personAt(org, 0);
  const session = await signIn(org, owner);
  const spaceName = `Drafts ${owner.username}`;
  const space = await spaceWith(session, spaceName, []);
  const web = org.web ?? discovery.bases.web;
  const knowledge = new KnowledgePage(session.page, web);
  if (
    !test.needs("surface.space_pages") ||
    !test.needs("surface.space_settings") ||
    !test.needs("surface.live")
  ) {
    await session.page.goto(knowledge.address(org.slug, space.slug).href);
    if (!test.needs("surface.space_pages"))
      await expectLinkNotice(session.page);
    return;
  }

  await createEntry(
    session,
    space,
    "Refund Policy",
    "How refunds work.",
    "Original refund guidance.",
  );
  await session.page.goto(
    knowledge.address(org.slug, space.slug, "Refund Policy").href,
  );
  await knowledge.expectEntryText("Original refund guidance.");

  await knowledge.openEntryAction("Refund Policy", "Edit entry");
  const body = await knowledge.write();
  const draft = "Updated refund guidance kept across archive.";
  await body.fill(draft);

  const settingsTab = await session.page.context().newPage();
  await settingsTab.goto(at(web, `${org.slug}/${space.slug}/settings`).href);
  await settingsTab
    .getByRole("button", { name: "Archive…", exact: true })
    .click();
  await settingsTab
    .getByRole("alertdialog")
    .getByRole("button", { name: "Archive the space", exact: true })
    .click();
  await expect(
    settingsTab.getByRole("button", { name: "Restore", exact: true }),
  ).toBeVisible();

  await expect(
    session.page.getByText(
      `\u2068${spaceName}\u2069 is archived, so this can’t be published.`,
      { exact: true },
    ),
  ).toBeVisible();
  await expect(body).toHaveValue(draft);
  await expect(
    session.page.getByRole("button", { name: "Publish", exact: true }),
  ).toBeDisabled();

  await settingsTab
    .getByRole("button", { name: "Restore", exact: true })
    .click();
  const publish = session.page.getByRole("button", {
    name: "Publish",
    exact: true,
  });
  await expect(publish).toBeEnabled();
  await settingsTab.close();

  await knowledge.submit("Publish");
  await knowledge.expectEntryText(draft);
});
