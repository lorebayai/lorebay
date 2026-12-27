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
  if (!test.needs("surface.space_pages")) {
    await session.page.goto(knowledge.address(org.slug, space.slug).href);
    await expectLinkNotice(session.page);
    return;
  }
  if (!test.needs("surface.space_settings")) {
    await session.page.goto(at(web, `${org.slug}/${space.slug}/settings`).href);
    await expectLinkNotice(session.page);
    return;
  }
  const hasLive = test.needs("surface.live");
  const liveRequests: string[] = [];
  if (!hasLive) {
    session.page.on("request", (request) => {
      if (new URL(request.url()).pathname.endsWith("/web/live")) {
        liveRequests.push(request.url());
      }
    });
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

  if (hasLive) {
    await expect(
      session.page.getByText(
        `\u2068${spaceName}\u2069 is archived, so this can’t be published.`,
        { exact: true },
      ),
    ).toBeVisible();
    await expect(
      session.page.getByText("This space is read-only.", { exact: true }),
    ).toHaveCount(0);
    await expect(body).toHaveValue(draft);
    await expect(
      session.page.getByRole("button", { name: "Publish", exact: true }),
    ).toBeDisabled();
  } else {
    await expect(body).toHaveValue(draft);
  }

  await settingsTab
    .getByRole("button", { name: "Restore", exact: true })
    .click();
  await expect(
    settingsTab.getByRole("button", { name: "Archive…", exact: true }),
  ).toBeVisible();
  const publish = session.page.getByRole("button", {
    name: "Publish",
    exact: true,
  });
  await expect(publish).toBeEnabled();
  await settingsTab.close();

  await knowledge.submit("Publish");
  // The confirmation diff also shows the draft; only the entry page has its menu.
  await expect(knowledge.entryMoreButton("Refund Policy")).toBeVisible();
  await knowledge.expectEntryText(draft);
  if (!hasLive) expect(liveRequests).toEqual([]);
});
