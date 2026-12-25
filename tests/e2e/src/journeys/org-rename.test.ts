import { randomUUID } from "node:crypto";

import type { Page, Request, Route } from "@playwright/test";

import { at, sameAddress } from "../address";
import { expect, test } from "../fixtures";
import {
  browserSignInNeeds,
  cliRecord,
  cliSignInNeeds,
  inboxAddress,
  needsAll,
  needsWithRefusals,
  openInbox,
  personAt,
  spaceWith,
} from "../flows";
import { KnowledgePage } from "../pages/knowledge";

const written = "Written before the address changed.";

function isPageRead(request: Request): boolean {
  const headers = request.headers();
  return headers.rsc === "1" && !headers["next-router-prefetch"];
}

/** Starts an entry in a second tab, and counts what both tabs load and read from here on. */
async function startWriting(
  reading: Page,
  web: string,
  org: string,
  space: string,
) {
  const tab = await reading.context().newPage();
  const knowledge = new KnowledgePage(tab, web);
  await knowledge.openLanding(org, space);
  const body = await knowledge.startEntry("Plan notes", written);
  const asked = { loads: 0, reads: 0 };
  for (const watched of [reading, tab])
    watched.on("request", (request) => {
      if (isPageRead(request)) asked.reads += 1;
      // A redirect's second hop is the same load.
      if (request.isNavigationRequest() && !request.redirectedFrom())
        asked.loads += 1;
    });
  // Registered before the rename, so only a read of the renamed org counts.
  const reread = tab.waitForRequest(isPageRead, { timeout: 60_000 });
  return { tab, knowledge, body, asked, reread };
}

test("core/shell/addresses: Rename an org, keeping old addresses and what I'm writing", async ({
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
  const orgId = needsAll(...cliSignInNeeds, "surface.web_api")
    ? cliRecord<{ id: string }>(
        await session.cli.run("namespace", "show", org.slug),
      ).id
    : undefined;

  await test.step("the org's Inbox address opens in its shell", async () => {
    await openInbox(signedIn, web, org.slug, org.name);
  });
  // Only a target with live updates tells an open tab that an address changed.
  const writing =
    space && test.needs("surface.live")
      ? await startWriting(signedIn, web, org.slug, space.slug)
      : undefined;

  const renamed = await target.renameOrg(
    org,
    `renamed-${randomUUID().slice(0, 8)}`,
  );

  if (writing && space) {
    await test.step("my open Inbox moves once, and the tab I'm writing in keeps my text", async () => {
      // The live stream backs off while the server restarts, so both tabs take a while to hear.
      await signedIn.waitForURL(
        (url) => sameAddress(url, inboxAddress(web, renamed.slug)),
        { timeout: 40_000 },
      );
      await (await (await writing.reread).response())?.finished();
      await expect(writing.body).toHaveValue(written);
      expect(writing.tab.url()).toBe(
        writing.knowledge.address(org.slug, space.slug).href,
      );
      expect(writing.asked.loads).toBe(1);
      // A tab that moves once needs only a few reads.
      expect(writing.asked.reads).toBeLessThan(10);
    });
  }

  // A live refresh on the old address can abort a navigation there; targets may omit live.
  const reopened = await signedIn.context().newPage();

  await test.step("the new slug opens the org on a new page, still signed in", async () => {
    await openInbox(reopened, web, renamed.slug, renamed.name);
  });

  await test.step("the old slug takes me to the new one", async () => {
    await openInbox(reopened, web, org.slug, renamed.name, renamed.slug);
  });

  if (orgId) {
    await test.step("an email link by ID takes me to the new one", async () => {
      await reopened.goto(inboxAddress(web, orgId).href);
      await reopened.waitForURL((url) =>
        sameAddress(url, inboxAddress(web, renamed.slug)),
      );
    });
  }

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

  if (!writing) return;
  const movedSpace = test.needs("surface.space_settings")
    ? `moved-${randomUUID().slice(0, 8)}`
    : undefined;
  if (movedSpace) {
    await test.step("the space's address changes too, and my text stays", async () => {
      await reopened.goto(
        at(web, `${renamed.slug}/${space.slug}/settings`).href,
      );
      await reopened.getByRole("button", { name: "Edit Address" }).click();
      await reopened.getByRole("textbox", { name: "Address" }).fill(movedSpace);
      const confirm = writing.tab
        .getByRole("region", { name: "Publish this change?", exact: true })
        .or(
          writing.tab.getByRole("alertdialog", {
            name: "Publish this change?",
            exact: true,
          }),
        );
      // Hold the space-rename refresh until the confirmation unmounts the editor fields.
      let holding = true;
      const paused: Route[] = [];
      const holdRefresh = (route: Route) => {
        if (holding && isPageRead(route.request())) paused.push(route);
        else void route.continue();
      };
      await writing.tab.route("**/*", holdRefresh);
      try {
        const refresh = writing.tab.waitForRequest(isPageRead, {
          timeout: 40_000,
        });
        await reopened.getByRole("button", { name: "Save" }).click();
        await writing.tab
          .getByRole("button", { name: "Publish", exact: true })
          .click();
        await expect(confirm).toBeVisible();
        await refresh;
      } finally {
        holding = false;
        await Promise.all(paused.splice(0).map((route) => route.continue()));
        await writing.tab.unroute("**/*", holdRefresh);
      }
      // The space's links carry its new address once the tab has drawn the change.
      await expect(
        writing.tab
          .getByRole("navigation", { name: "Annual plans sections" })
          .getByRole("link", { name: "Tasks" }),
      ).toHaveAttribute("href", new RegExp(movedSpace), { timeout: 40_000 });
      await expect(confirm).toBeVisible();
      await expect(confirm).toContainText(written);
      expect(writing.tab.url()).toBe(
        writing.knowledge.address(org.slug, space.slug).href,
      );
      await confirm
        .getByRole("button", { name: "Publish", exact: true })
        .click();
    });
  } else {
    await writing.knowledge.submit("Publish");
  }
  await writing.knowledge.expectEntryText(written);
  await expect(writing.tab).toHaveURL(
    writing.knowledge.address(
      renamed.slug,
      movedSpace ?? space.slug,
      "plan-notes",
    ).href,
  );
});
