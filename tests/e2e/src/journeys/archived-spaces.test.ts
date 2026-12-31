import type { Page, Request } from "@playwright/test";

import { at } from "../address";
import { expect, test, type Session } from "../fixtures";
import {
  agentNeeds,
  cliRecord,
  joinSpace,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
} from "../flows";
import type { Agent } from "../mcp";
import { expectLinkNotice } from "../pages/notices";
import { TaskPage } from "../pages/tasks";

async function archiveSpace(owner: Session, spaceId: string) {
  cliRecord(await owner.cli.run("space", "archive", spaceId, "--yes"));
}

async function finishTask(agent: Agent, spaceId: string) {
  const { task_id, key } = toolRecord<{ task_id: string; key: string }>(
    await toolWrite(agent, "start_task", {
      space_id: spaceId,
      title: "Move the guides",
    }),
  );
  toolRecord(
    await toolWrite(agent, "finish_task", {
      task_id,
      state: "done",
      result: { headline: "Moved the guides." },
    }),
  );
  return key;
}

async function liveStreamInterruption(page: Page) {
  const { promise: paused, resolve } = Promise.withResolvers<undefined>();
  let interrupted = false;
  // Keep the page's other reads online while EventSource reconnects.
  await page.addInitScript(() => {
    const Source = window.EventSource;
    window.EventSource = class extends Source {
      constructor(url: string | URL, options?: EventSourceInit) {
        super(url, options);
        window.addEventListener("drop-live-stream", () => {
          if (this.readyState === Source.OPEN)
            this.dispatchEvent(new Event("error"));
        });
      }
    };
  });
  await page.route("**/web/live?*", async (route) => {
    if (interrupted) await paused;
    const url = new URL(route.request().url());
    // A replay at startup can queue a refresh before the interruption.
    url.searchParams.delete("read_ms_ago");
    await route.continue({ url: url.href });
  });
  return {
    async disconnect() {
      interrupted = true;
      await page.evaluate(() => {
        window.dispatchEvent(new Event("drop-live-stream"));
      });
    },
    reconnect() {
      resolve(undefined);
    },
  };
}

async function expectSpaceSections(page: Page, settings: boolean) {
  const section = test.needs("surface.overview") ? "Overview" : "Tasks";
  await expect(
    page.getByRole("link", { name: section, exact: true }).first(),
  ).toBeVisible();
  if (settings)
    await expect(
      page.getByRole("link", { name: "Settings", exact: true }).first(),
    ).toBeVisible();
}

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
  await archiveSpace(owner, space.id);

  const web = org.web ?? discovery.bases.web;
  await owner.page.goto(at(web, org.slug).href);
  if (!test.needs("surface.namespace_page")) {
    await expectLinkNotice(owner.page);
    return;
  }
  const chooseVisibility = async (label: string) => {
    await owner.page.getByRole("button", { name: /^Display/u }).click();
    await owner.page.getByRole("menuitem", { name: /^Visibility/u }).click();
    await owner.page
      .getByRole("menuitemradio", { name: label, exact: true })
      .click();
    await owner.page.keyboard.press("Escape");
  };
  await chooseVisibility("Archived");
  await expect(owner.page).toHaveURL(/visibility=archived/u);
  await owner.page.reload();
  await expect(owner.page).toHaveURL(/visibility=archived/u);
  const searchButton = owner.page.getByRole("button", {
    name: "Search spaces",
  });
  if (await searchButton.isVisible()) await searchButton.click();
  await owner.page.getByRole("searchbox", { name: "Search spaces" }).fill(name);
  const pages = test.needs("surface.space_pages");
  const settings = test.needs("surface.space_settings");
  const row = owner.page.getByRole(pages ? "link" : "button", { name });
  await row.click();

  const record = owner.page.getByRole("dialog", { name });
  await expect(record.getByText("Archived by")).toBeVisible();
  const openSpace = record.getByRole("link", { name: "Open space" });
  if (pages) {
    const directory = owner.page.url();
    await openSpace.click();
    await expectSpaceSections(owner.page, settings);
    await owner.page.goto(directory);
    await row.click();
  } else {
    await expect(openSpace).toHaveCount(0);
  }
  const restore = record.getByRole("button", { name: "Restore", exact: true });
  if (!settings) {
    await expect(restore).toHaveCount(0);
    return;
  }
  await restore.click();
  await expect(record).toBeHidden();
  await chooseVisibility("All");
  await expect(row).toBeVisible();
});

test("web/spaces/spaces: Restore again after a lost reply and a new archive", async ({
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
      "surface.space_settings",
    ))
  )
    return;

  const owner = await signIn(org, personAt(org, 0));
  const space = await spaceWith(owner, "Handoff notes");
  await archiveSpace(owner, space.id);
  const settings = at(
    org.web ?? discovery.bases.web,
    `${org.slug}/${space.slug}/settings`,
  );
  // Keep the first archive on screen until the retry reads the newer one.
  await owner.page.route("**/web/live?*", () => {});
  await owner.page.goto(settings.href);
  const restore = owner.page.getByRole("button", {
    name: "Restore",
    exact: true,
  });
  const submitted: string[] = [];
  await owner.page.route(
    (url) => url.pathname === settings.pathname,
    async (route) => {
      const request = route.request();
      if (request.method() !== "POST") return route.continue();
      submitted.push(request.postData() ?? "");
      if (submitted.length !== 1) return route.continue();
      const response = await route.fetch();
      expect(response.ok()).toBe(true);
      await archiveSpace(owner, space.id);
      await route.abort("connectionreset");
    },
  );
  await restore.click();
  await expect.poll(() => submitted.length).toBe(1);
  await expect(restore).toBeEnabled();
  await restore.click();
  await expect.poll(() => submitted.length).toBe(2);
  expect(submitted[0]).toBe(submitted[1]);
  await expect(restore).toBeEnabled();
  await restore.click();
  await expect(restore).toHaveCount(0);
  expect(submitted).toHaveLength(3);
  expect(submitted[2]).not.toBe(submitted[1]);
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
  await archiveSpace(owner, space.id);
  const web = org.web ?? discovery.bases.web;
  const spacePath = `${org.slug}/${space.slug}`;
  await owner.page.goto(at(web, `${spacePath}/members`).href);
  if (!test.needs("surface.space_pages")) {
    await expectLinkNotice(owner.page);
    if (test.needs("surface.files_page")) {
      await owner.page.goto(at(web, `${spacePath}/files`).href);
      await expect(owner.page.getByText(/^Archived by /u)).toBeVisible();
    }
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

test("web/spaces/spaces: See a space restored while its task history was disconnected", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
  openContext,
}) => {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      ...agentNeeds,
      "surface.web_api",
      "surface.space_settings",
      "surface.live",
      "surface.live_view",
    ))
  )
    return;

  const person = personAt(org, 0);
  const owner = await signIn(org, person);
  const space = await spaceWith(owner, "Transfer notes");
  const agent = await connect(org, person, "Migration guide");
  await joinSpace(owner, agent, space, "Migration guide");
  const key = await finishTask(agent, space.id);
  await archiveSpace(owner, space.id);

  const context = await openContext(await owner.page.context().storageState());
  const history = await context.newPage();
  const live = await liveStreamInterruption(history);
  const task = new TaskPage(history, org.web ?? discovery.bases.web);
  const restore = history.getByRole("button", { name: /^Restore$/u });
  const archived = history.getByText(/^Archived by /u);
  const forTask = (request: Request) =>
    request.resourceType() === "eventsource" &&
    new URL(request.url()).searchParams.get("live_view") === key;
  const streamOpens = () =>
    history.waitForResponse((reply) => reply.ok() && forTask(reply.request()));
  const opened = streamOpens();
  await task.openLive(org.slug, space.slug, key);
  await opened;
  await expect(archived).toBeVisible();
  await expect(restore).toBeVisible();
  const loadedAt = await history.evaluate(() => performance.timeOrigin);
  const path = new URL(history.url()).pathname;
  const firstRefresh = history.waitForEvent("requestfinished", (request) => {
    const url = new URL(request.url());
    return url.pathname === path && url.searchParams.has("_rsc");
  });
  await live.disconnect();
  await firstRefresh;
  cliRecord(await owner.cli.run("space", "restore", space.id));
  const reconnected = streamOpens();
  live.reconnect();
  await reconnected;
  await expect(archived).toHaveCount(0, { timeout: 30_000 });
  await expect(restore).toHaveCount(0);
  await task.expectTitle("Move the guides");
  expect(await history.evaluate(() => performance.timeOrigin)).toBe(loadedAt);
});
