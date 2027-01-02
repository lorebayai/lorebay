import type { Page, Route } from "@playwright/test";

import { expect, test } from "../fixtures";
import {
  createEntry,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
} from "../flows";
import { KnowledgePage } from "../pages/knowledge";
import { openRelay } from "../relay";

const sizes = {
  "on a computer": { width: 1280, height: 720 },
  "on a phone": { width: 390, height: 844 },
};

function answerForServer(route: Route) {
  return route.fulfill({ status: 530, body: "Origin is unreachable" });
}

/** Drops the connection in the page's next read of itself; `dropped` settles once it has. */
async function cutNextPageRead(
  page: Page,
  relay: Awaited<ReturnType<typeof openRelay>>,
) {
  const { protocol, pathname } = new URL(page.url());
  if (protocol === "http:") return { dropped: relay.cutNextRead(pathname) };
  // The relay sees only ciphertext over TLS, so there the browser drops the read before sending it.
  const { promise: dropped, resolve } = Promise.withResolvers<undefined>();
  const isRead = (url: URL) =>
    url.pathname === pathname && url.searchParams.has("_rsc");
  let cut = false;
  async function cutRead(route: Route) {
    const headers = route.request().headers();
    if (cut || !("rsc" in headers) || "next-router-prefetch" in headers) {
      await route.continue();
      return;
    }
    cut = true;
    relay.cut();
    await route.abort("connectionreset");
    // Unrouting first would send the held read on: Playwright continues a removed handler's request.
    await page.unroute(isRead, cutRead);
    resolve(undefined);
  }
  await page.route(isRead, cutRead);
  return { dropped };
}

for (const [size, viewport] of Object.entries(sizes)) {
  test(`web/shell/not-found: Keep the entry I'm writing through a dropped connection ${size}`, async ({
    target,
    discovery,
    page,
    signIn,
    openContext,
  }) => {
    const org = await target.makeOrg(1);
    const web = org.web ?? discovery.bases.web;
    if (
      !(await needsWithRefusals(
        { discovery, page, org },
        ...signInNeeds,
        "surface.web_api",
      )) ||
      !test.needs("surface.space_pages") ||
      !test.needs("surface.live")
    ) {
      return;
    }
    const person = personAt(org, 0);
    const session = await signIn(org, person);
    const space = await spaceWith(session, `Drop ${size} ${person.username}`);
    const relay = await openRelay();

    try {
      const context = await openContext(
        await session.page.context().storageState(),
        { proxy: relay.proxy, viewport },
      );
      const writer = await context.newPage();
      const knowledge = new KnowledgePage(writer, web);
      await knowledge.openLanding(org.slug, space.slug);
      const written = "Written before the connection dropped.";
      const body = await knowledge.startEntry("Drop notes", written);
      const offline = writer.getByText("You’re offline.");

      // Someone else's change makes the page read itself again, and the drop lands in that read.
      const { dropped } = await cutNextPageRead(writer, relay);
      await createEntry(session, space, "about.md", "About", "Added at first.");
      await dropped;
      await expect(offline).toBeVisible();
      // `toBeVisible` passes under a full-screen view; a trial click doesn't.
      await writer
        .getByRole("button", { name: "Try again" })
        .click({ trial: true });
      const confirm = await knowledge.submit("Publish");
      await expect(confirm).toContainText(
        "No answer came back. It may have been saved.",
      );
      await expect(
        confirm.getByRole("button", { name: "Check again" }),
      ).toBeVisible();
      await confirm.getByRole("button", { name: "Cancel" }).click();
      await expect(body).toHaveValue(written);

      await createEntry(session, space, "away.md", "Away", "Added meanwhile.");
      relay.restore();
      // The live stream backs off while the connection is down, so reconnecting takes a while.
      await expect(offline).toBeHidden({ timeout: 40_000 });
      if (size === "on a computer") {
        await expect(
          writer.getByRole("link", { name: /^Away\.md\b/ }).first(),
        ).toBeVisible();
      }
      await expect(body).toHaveValue(written);
      await knowledge.submit("Publish");
      // The confirmation's diff shows the text too; only the entry's own page has its menu.
      await expect(knowledge.entryMoreButton("Drop notes")).toBeVisible();
      await knowledge.expectEntryText(written);

      // The server restarts behind a proxy, which answers 530 for it meanwhile.
      await context.route("**/*", answerForServer);
      relay.cut();
      // The second retry, so the page has acted on what the first one got.
      for (let retry = 0; retry < 2; retry++)
        await writer.waitForResponse("**/web/live?*");
      const away = writer.getByText("is away for a moment.");
      await expect(away).toBeVisible();
      await knowledge.expectEntryText(written);
      await context.unroute("**/*", answerForServer);
      relay.restore();
      await expect(away).toBeHidden({ timeout: 40_000 });
      if (size === "on a phone") {
        await knowledge.openLanding(org.slug, space.slug);
        await expect(
          writer.getByRole("link", { name: /^Away\.md\b/ }).first(),
        ).toBeVisible();
      }
    } finally {
      relay.close();
    }
  });
}

test("web/shell/not-found: Retrying a publish whose reply was dropped finishes as done", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const web = org.web ?? discovery.bases.web;
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      "surface.web_api",
    )) ||
    !test.needs("surface.space_pages")
  ) {
    return;
  }
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const space = await spaceWith(session, `Lost reply ${person.username}`);
  const knowledge = new KnowledgePage(session.page, web);
  await knowledge.openLanding(org.slug, space.slug);
  const written = "Saved by the server before the reply was dropped.";
  await knowledge.startEntry("Lost reply notes", written);

  let dropped = false;
  let committedStatus = 0;
  const dropOnce = async (route: Route) => {
    const request = route.request();
    if (
      !dropped &&
      request.method() === "POST" &&
      "next-action" in request.headers()
    ) {
      dropped = true;
      const response = await route.fetch();
      committedStatus = response.status();
      await route.abort("connectionreset");
      return;
    }
    await route.continue();
  };
  await session.page.route("**/*", dropOnce);
  const confirm = await knowledge.submit("Publish");
  await expect(confirm).toContainText(
    "No answer came back. It may have been saved.",
  );
  await expect(
    confirm.getByRole("button", { name: "Check again" }),
  ).toBeVisible();
  expect(committedStatus).toBeGreaterThanOrEqual(200);
  expect(committedStatus).toBeLessThan(300);
  await session.page.unroute("**/*", dropOnce);

  // Confirm the refreshed folder already lists the saved entry, so the retry
  // genuinely exercises skipping the client's duplicate-title check.
  await confirm.getByRole("button", { name: "Cancel" }).click();
  await expect(
    session.page.getByRole("link", { name: /^Lost reply notes\b/ }).first(),
  ).toBeVisible();
  await knowledge.submit("Publish");
  await expect(knowledge.entryMoreButton("Lost reply notes")).toBeVisible();
  await knowledge.expectEntryText(written);
});
