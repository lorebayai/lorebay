import { randomUUID } from "node:crypto";

import { at, sameAddress } from "../address";
import { expect, test } from "../fixtures";
import {
  browserSignInNeeds,
  cliSignInNeeds,
  needsAll,
  needsWithRefusals,
  openInbox,
  personAt,
  spaceWith,
} from "../flows";

test("core/shell/addresses: Rename an org and find its old address still opens it", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const org = await target.makeOrg(1, { own: true });
  if (
    !(await needsWithRefusals({ discovery, page, org }, ...browserSignInNeeds))
  ) {
    return;
  }
  const session = await signIn(org, personAt(org, 0));
  const signedIn = session.page;
  const web = org.web ?? discovery.bases.web;
  const space = needsAll(
    ...cliSignInNeeds,
    "surface.web_api",
    "surface.space_pages",
  )
    ? await spaceWith(session, "Annual plans")
    : undefined;

  await test.step("the org's Inbox address opens in its shell", async () => {
    await openInbox(signedIn, web, org.slug, org.name);
  });

  const renamed = await target.renameOrg(
    org,
    `renamed-${randomUUID().slice(0, 8)}`,
  );

  // A live refresh on the old address can abort a navigation there; targets may omit live.
  const reopened = await signedIn.context().newPage();

  await test.step("the new slug opens the org on a new page, still signed in", async () => {
    await openInbox(reopened, web, renamed.slug, renamed.name);
  });

  await test.step("the old slug takes me to the new one", async () => {
    await openInbox(reopened, web, org.slug, renamed.name, renamed.slug);
  });

  if (!space) return;
  await test.step("an old bookmark opens the space's tasks as the current space", async () => {
    await reopened.goto(at(web, `${org.slug}/${space.slug}/tasks?own=1`).href);
    const tasks = at(web, `${renamed.slug}/${space.slug}/tasks?own=1`);
    await reopened.waitForURL((url) => sameAddress(url, tasks));
    const sections = reopened.getByRole("navigation", {
      name: "Annual plans sections",
    });
    await expect(sections.getByRole("link", { name: "Tasks" })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });
});
