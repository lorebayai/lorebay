import { randomUUID } from "node:crypto";

import { at, sameAddress } from "../address";
import { expect, test } from "../fixtures";
import {
  browserSignInNeeds,
  cliSignInNeeds,
  inboxAddress,
  needsAll,
  needsWithRefusals,
  openInbox,
  personAt,
  spaceWith,
} from "../flows";
import { KnowledgePage } from "../pages/knowledge";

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

test("core/shell/addresses: Keep what I'm writing while addresses change", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const org = await target.makeOrg(1, { own: true });
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...browserSignInNeeds,
      ...cliSignInNeeds,
      "surface.web_api",
    )) ||
    !test.needs("surface.space_pages") ||
    !test.needs("surface.live")
  ) {
    return;
  }
  const session = await signIn(org, personAt(org, 0));
  const web = org.web ?? discovery.bases.web;
  const space = await spaceWith(session, "Annual plans");
  const reading = session.page;
  await openInbox(reading, web, org.slug, org.name);
  const writing = await reading.context().newPage();
  const knowledge = new KnowledgePage(writing, web);
  await knowledge.openLanding(org.slug, space.slug);
  const written = "Written before the address changed.";
  const body = await knowledge.startEntry("Plan notes", written);
  const loads: string[] = [];
  const reads: string[] = [];
  for (const tab of [reading, writing]) {
    tab.on("request", (request) => {
      const headers = request.headers();
      if (request.isNavigationRequest()) {
        if (!request.redirectedFrom()) loads.push(request.url());
      } else if (headers.rsc && !headers["next-router-prefetch"]) {
        reads.push(request.url());
      }
    });
  }

  // Registered before the rename, so only a read of the renamed org counts.
  const reread = writing.waitForRequest(
    (request) => {
      const headers = request.headers();
      return headers.rsc === "1" && !headers["next-router-prefetch"];
    },
    { timeout: 60_000 },
  );
  const slug = `renamed-${randomUUID().slice(0, 8)}`;
  await target.renameOrg(org, slug);
  // The live stream backs off while the server restarts, so both tabs take a while to hear.
  await reading.waitForURL((url) => sameAddress(url, inboxAddress(web, slug)), {
    timeout: 40_000,
  });
  await (await (await reread).response())?.finished();
  await expect(body).toHaveValue(written);
  expect(writing.url()).toBe(knowledge.address(org.slug, space.slug).href);
  expect(loads).toHaveLength(1);
  // A tab that moves once needs only a few reads.
  expect(reads.length).toBeLessThan(10);

  const moved = `moved-${randomUUID().slice(0, 8)}`;
  await reading.goto(at(web, `${slug}/${space.slug}/settings`).href);
  await reading.getByRole("button", { name: "Edit Address" }).click();
  await reading.getByRole("textbox", { name: "Address" }).fill(moved);
  await reading.getByRole("button", { name: "Save" }).click();
  // The space's links carry its new address once the tab has drawn the change.
  await expect(
    writing
      .getByRole("navigation", { name: "Annual plans sections" })
      .getByRole("link", { name: "Tasks" }),
  ).toHaveAttribute("href", new RegExp(moved), { timeout: 40_000 });
  await expect(body).toHaveValue(written);
  expect(writing.url()).toBe(knowledge.address(org.slug, space.slug).href);

  await knowledge.submit("Publish");
  await knowledge.expectEntryText(written);
});
