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
import { SpaceSettingsPage } from "../pages/space-settings";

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
    return expectLinkNotice(session.page);
  }
  const settings = new SpaceSettingsPage(
    await session.page.context().newPage(),
    web,
  );
  if (!test.needs("surface.space_settings")) {
    await settings.open(org.slug, space.slug);
    return expectLinkNotice(session.page.context().pages()[1] ?? session.page);
  }
  const hasLive = test.needs("surface.live");
  const liveRequests: string[] = [];
  if (!hasLive) {
    session.page.on("request", (request) => {
      if (new URL(request.url()).pathname.endsWith("/web/live"))
        liveRequests.push(request.url());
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
  await knowledge.openEntryAction("Refund Policy", "Edit entry");
  const body = await knowledge.write();
  const draft = "Updated refund guidance kept across archive.";
  await body.fill(draft);
  await settings.open(org.slug, space.slug);
  await settings.archive();
  if (hasLive) {
    await expect(
      session.page.getByText(
        `\u2068${spaceName}\u2069 is archived, so this can’t be published.`,
        { exact: true },
      ),
    ).toBeVisible();
    await expect(
      session.page.getByRole("button", { name: "Publish", exact: true }),
    ).toBeDisabled();
  }
  await expect(body).toHaveValue(draft);
  await settings.restore();
  await expect(
    session.page.getByRole("button", { name: "Publish", exact: true }),
  ).toBeEnabled();
  await knowledge.submit("Publish");
  await expect(knowledge.entryMoreButton("Refund Policy")).toBeVisible();
  await knowledge.expectEntryText(draft);
  if (!hasLive) expect(liveRequests).toEqual([]);
});
