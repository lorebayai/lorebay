import {
  expect,
  expectGenericPage,
  expectLinkNotice,
  isSignInFor,
  personAt,
  Shell,
} from "../index";
import { test } from "./fixture";

for (const signedIn of [true, false]) {
  test(`web/host-pages/access: Refuse an unreleased page ${signedIn ? "signed in" : "signed out"}`, async ({
    target,
    discovery,
    hostRun,
    page,
    signIn,
  }) => {
    const org = await target.makeOrg(1);
    const reader = signedIn ? (await signIn(org, personAt(org, 0))).page : page;
    hostRun.backend.set({ page: false });
    const address = new URL("/help", discovery.bases.web);
    await reader.goto(address.href);
    if (signedIn) await expectLinkNotice(reader);
    else
      await reader.waitForURL((url) =>
        isSignInFor(url, discovery.bases.web, address),
      );
    expect(hostRun.backend.counts.payload).toBe(0);
  });
}

test("web/account/accounts: Send an old link with a refused sign-in to sign in", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  hostRun.backend.set({ shortLinks: true, refusal: "auth.unauthorized" });
  const link = new URL("/s/old", discovery.bases.web);
  await page.goto(link.href);
  await page.waitForURL((url) => isSignInFor(url, discovery.bases.web, link));
});

test("web/account/accounts: Draw the deletion page for a deleted sign-in where deletion is unreleased", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  hostRun.backend.set({ refusal: "caller.account_deleted" });
  await page.goto(discovery.bases.web + "/account-deleted");
  await expectLinkNotice(page);
});

test("web/host-pages/navigation: List a host page in the rail, phone and filtered search", async ({
  target,
  discovery,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  await page.goto(discovery.bases.web + "/help");
  const shell = new Shell(page, discovery.bases.web);
  await shell.expectNamespace(org.name);
  await expect(shell.areaLink("Directory")).toBeVisible();
  await expect(shell.areaLink("fixture_handler")).toHaveCount(0);
  const palette = await shell.searchPages("Directory");
  await expect(
    palette.getByRole("option", { name: /Directory/u }),
  ).toBeVisible();
  await palette.getByRole("combobox").fill("fixture_handler");
  await expect(
    palette.getByRole("option", { name: /fixture_handler/u }),
  ).toHaveCount(0);
  await shell.closeSearch();
  await shell.usePhone();
  await expect(shell.phoneLink("Directory")).toBeVisible();
  await expect(shell.phoneLink("fixture_handler")).toHaveCount(0);
});

test("web/host-pages/live: Refresh a host page on its declared hint", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  hostRun.backend.set({ live: true });
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  await page.goto(discovery.bases.web + "/help");
  const counter = page.locator("#fixture");
  await expect(counter).toHaveAttribute("data-page-reads", /^\d+$/u);
  const before = await counter.getAttribute("data-page-reads");
  await expect.poll(() => hostRun.backend.streams.size).toBeGreaterThan(0);
  hostRun.backend.audit();
  await expect(counter).not.toHaveAttribute("data-page-reads", before ?? "");
});

test("web/host-pages/surfaces: Expose host releases to a fill and a guarded read", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  await page.goto(discovery.bases.web + "/help");
  await expect(
    page.getByRole("link", { name: "Reports", exact: true }),
  ).toHaveAttribute("href", "#fixture");
  expect(hostRun.backend.counts.extra).toBe(0);
  hostRun.backend.set({ extra: true });
  await page.reload();
  await expect(
    page.getByRole("link", { name: "Reports", exact: true }),
  ).toHaveAttribute("href", "#fixture-extra");
  await expect(page.locator("#fixture")).toHaveAttribute(
    "data-extra-reads",
    "1",
  );
  expect(hostRun.backend.counts.extra).toBe(1);

  const problem = {
    type: "about:blank",
    title: "Conflict",
    status: 409,
    code: "example.record_busy",
    detail: "This record is busy.",
    exit_code: 1,
    reason: "busy",
  };
  const members = { affected: [{ key: "T-1", reason: null }], count: 1 };
  for (const [body, expected] of [
    [
      { ...problem, ...members },
      { kind: "problem", members },
    ],
    [problem, { kind: "problem", members: {} }],
    [{ ...problem, ...members, code: 409 }, { kind: "invalid_answer" }],
  ]) {
    hostRun.backend.set({ extraProblem: JSON.stringify(body) });
    const response = await page.request.get(
      discovery.bases.web + "/web/fixture",
    );
    expect(await response.json()).toStrictEqual(expected);
  }
});

test("web/host-pages/roles: Offer a host role only while released", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  for (const released of [false, true]) {
    hostRun.backend.set({ extra: released });
    await page.goto(discovery.bases.web + "/help?roles=1");
    await page.getByRole("button", { name: /^Role for /u }).click();
    await expect(
      page.getByRole("menuitemradio", { name: /^Member/u }),
    ).toBeVisible();
    await expect(
      page.getByRole("menuitemradio", { name: /^Reader/u }),
    ).toHaveCount(released ? 1 : 0);
    await page.keyboard.press("Escape");
  }
  hostRun.backend.set({ extra: false });
  await page.goto(discovery.bases.web + "/help?roles=filter");
  const roleFilter = page.getByRole("combobox", {
    name: "Filter by role, Reader",
    exact: true,
  });
  await expect(roleFilter).toHaveText("Reader");
  await roleFilter.click();
  await page.getByRole("option", { name: "All roles", exact: true }).click();
  await page
    .getByRole("combobox", { name: "Filter by role, All roles", exact: true })
    .click();
  await expect(
    page.getByRole("option", { name: "Reader", exact: true }),
  ).toHaveCount(0);
  await page.keyboard.press("Escape");
  await new Shell(page, discovery.bases.web).usePhone();
  await page.goto(discovery.bases.web + "/help?roles=filter&phone=1");
  await page.getByRole("button", { name: "Filters · 1", exact: true }).click();
  await expect(
    page.getByRole("button", {
      name: "Remove Role: \u2068Reader\u2069",
      exact: true,
    }),
  ).toBeVisible();
});

test("web/host-pages/access: Refuse an unknown gate ID", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  await page.goto(discovery.bases.web + "/help?unknown=1");
  await expectGenericPage(page);
  expect(hostRun.backend.counts.payload).toBe(0);
});

const publicTest = test.extend({ variant: "any" });
publicTest.describe("public audience", () => {
  publicTest(
    "web/host-pages/access: Serve an any page signed out",
    async ({ discovery, page }) => {
      await page.goto(discovery.bases.web + "/help");
      await expect(
        page.getByRole("heading", { name: "Directory", exact: true }),
      ).toBeVisible();
    },
  );
  publicTest(
    "web/host-settings/access: Serve a signed-out Settings page past a refused sign-in",
    async ({ target, discovery, hostRun, signIn }) => {
      const org = await target.makeOrg(1);
      const { page } = await signIn(org, personAt(org, 0));
      hostRun.backend.set({ refusal: "session.ended" });
      await page.goto(discovery.bases.web + `/${org.slug}/settings/calendars`);
      await expect(
        page.getByRole("heading", { name: "Directory", exact: true }),
      ).toBeVisible();
    },
  );
  for (const refusal of [
    "caller.account_deleted",
    "session.ended",
    "caller.account_stopped",
  ]) {
    publicTest(
      `web/host-pages/access: Serve an any page as signed out after ${refusal}`,
      async ({ target, discovery, hostRun, signIn }) => {
        const org = await target.makeOrg(1);
        const { page } = await signIn(org, personAt(org, 0));
        hostRun.backend.set({ refusal });
        const address = discovery.bases.web + "/help?bare=1";
        expect((await page.goto(address))?.status()).toBe(200);
        await expect(
          page.getByRole("heading", { name: "Directory", exact: true }),
        ).toBeVisible();
      },
    );
  }
});
const permissionTest = test.extend({ variant: "permission" });
permissionTest.describe("permission", () => {
  permissionTest(
    "web/host-pages/access: Refuse a reader without the permission",
    async ({ target, discovery, hostRun, signIn }) => {
      const org = await target.makeOrg(1);
      const { page } = await signIn(org, personAt(org, 0));
      await page.goto(discovery.bases.web + "/help");
      await expectGenericPage(page);
      expect(hostRun.backend.counts.payload).toBe(0);
    },
  );
});

const signedOutTest = test.extend({ variant: "signed_out" });
signedOutTest.describe("signed_out", () => {
  signedOutTest(
    "web/host-pages/access: Send a signed-in reader of a signed-out page to its next page",
    async ({ target, discovery, signIn }) => {
      const org = await target.makeOrg(1);
      const { page } = await signIn(org, personAt(org, 0));
      await page.goto(discovery.bases.web + "/help?next=/settings/profile");
      await page.waitForURL(discovery.bases.web + "/settings/profile");
      await page.goto(discovery.bases.web + "/help");
      await page.waitForURL(discovery.bases.web + "/");
    },
  );
});

const staticTest = test.extend({ variant: "static" });
staticTest.describe("static precedence", () => {
  staticTest(
    "web/host-pages/navigation: Prefer a shared static segment",
    async ({ target, discovery, signIn }) => {
      const org = await target.makeOrg(1);
      const { page } = await signIn(org, personAt(org, 0));
      await page.goto(discovery.bases.web + "/settings/profile");
      await expectLinkNotice(page);
    },
  );
});

const modeTest = test.extend({ variant: "mode" });
modeTest.describe("nav mode", () => {
  modeTest(
    "web/host-pages/navigation: List and redirect a host page in a nav mode",
    async ({ target, discovery, hostRun, signIn }) => {
      const org = await target.makeOrg(1);
      const { page } = await signIn(org, personAt(org, 0));
      await page.goto(discovery.bases.web + "/settings/directory");
      const shell = new Shell(page, discovery.bases.web);
      await expect(shell.areaLink("Directory")).toBeVisible();
      await expect(shell.areaLink("Reports")).toBeVisible();
      const palette = await shell.searchPages("Directory");
      await expect(
        palette.getByRole("option", { name: /Directory/u }),
      ).toBeVisible();
      await shell.closeSearch();
      await shell.usePhone();
      await expect(shell.phoneLink("Directory")).toBeVisible();
      hostRun.backend.set({ redirect: true });
      await page.reload();
      await expect(page).toHaveURL(discovery.bases.web + "/settings/profile");
      await expectLinkNotice(page);
    },
  );
  modeTest(
    "web/host-pages/navigation: Ignore an unknown nav entry",
    async ({ target, discovery, hostRun, signIn }) => {
      const org = await target.makeOrg(1);
      const { page } = await signIn(org, personAt(org, 0));
      hostRun.backend.set({ unknown: true });
      await page.goto(discovery.bases.web + "/settings/directory");
      await expect(
        page.getByRole("heading", { name: "Directory", exact: true }),
      ).toBeVisible();
      await expect(
        page.getByRole("link", { name: "unknown_fixture", exact: true }),
      ).toHaveCount(0);
      await expect(
        page.getByRole("button", { name: "Search", exact: true }),
      ).toHaveCount(0);
      const before = hostRun.backend.counts.payload;
      await page.goto(discovery.bases.web + "/settings/other");
      await expectGenericPage(page);
      await expect(page.getByRole("main")).toHaveCount(1);
      expect(hostRun.backend.counts.payload).toBe(before);
    },
  );
});

const spaceModeTest = test.extend({ variant: "space_mode" });
spaceModeTest.describe("space nav mode", () => {
  spaceModeTest(
    "web/host-pages/navigation: Enter and switch spaces through an allowed host page",
    async ({ target, discovery, signIn }) => {
      const org = await target.makeOrg(1);
      const { page } = await signIn(org, personAt(org, 0));
      await page.goto(discovery.bases.web + "/settings/profile");
      const shell = new Shell(page, discovery.bases.web);
      await shell.areaLink("Spaces").click();
      await expect(page).toHaveURL(
        discovery.bases.web + "/help/sample-team/first/reports",
      );
      await expect(
        page.getByRole("heading", { name: "Directory", exact: true }),
      ).toBeVisible();
      await page
        .getByRole("button", { name: "Customer research", exact: true })
        .click();
      await page
        .getByRole("menuitemradio", { name: "Crew launch", exact: true })
        .click();
      await expect(page).toHaveURL(
        discovery.bases.web + "/help/sample-team/second/reports",
      );
      await page.getByRole("link", { name: "Profile", exact: true }).click();
      await expectLinkNotice(page);
      await shell.areaLink("Spaces").click();
      await expect(page).toHaveURL(
        discovery.bases.web + "/help/sample-team/second/reports",
      );
    },
  );
});

const settingsTest = test.extend({ variant: "settings" });
settingsTest.describe("Settings sections", () => {
  for (const scope of ["personal", "namespace"] as const) {
    settingsTest(
      `web/host-settings/navigation: Open a ${scope} section inside one Settings frame`,
      async ({ target, discovery, hostRun, signIn }) => {
        const org = await target.makeOrg(1);
        const { page } = await signIn(org, personAt(org, 0));
        const path =
          scope === "personal"
            ? "/settings/working-hours"
            : `/${org.slug}/settings/calendars`;
        const label = scope === "personal" ? "Working hours" : "Calendars";
        const shell = new Shell(page, discovery.bases.web);
        await page.goto(discovery.bases.web + path);
        await expect(page.getByRole("main")).toHaveCount(1);
        await expect(shell.settingsItem(label)).toHaveAttribute(
          "aria-current",
          "page",
        );
        await expect(
          page.getByRole("heading", { name: label, exact: true, level: 1 }),
        ).toBeVisible();
        if (scope === "personal") {
          const changeHours = page.getByRole("button", {
            name: "Change hours",
            exact: true,
          });
          await changeHours.press("Enter");
          const edit = page.getByRole("dialog", {
            name: "Change hours",
            exact: true,
          });
          await edit
            .getByRole("button", { name: "Cancel", exact: true })
            .click();
          await expect(changeHours).toBeFocused();
          await changeHours.click();
          await edit.getByLabel("Start", { exact: true }).fill("08:30");
          await edit.getByRole("button", { name: "Save", exact: true }).click();
          await expect(
            page.getByText("8:30 AM to 5:30 PM", { exact: true }),
          ).toBeVisible();
          const away = page.getByRole("switch", {
            name: "Show me as away outside these hours",
          });
          await away.press("Space");
          await expect(away).toHaveAttribute("aria-checked", "false");
          await page.goto(discovery.bases.web + "/settings/other");
          await expect(
            page.getByRole("heading", {
              name: "Language and region",
              exact: true,
              level: 1,
            }),
          ).toBeVisible();
          await expect(shell.currentSettingsItem()).toHaveCount(0);
          await shell.settingsItem(label).click();
          await expect(page).toHaveURL(discovery.bases.web + path);
          await expect(shell.settingsItem(label)).toHaveAttribute(
            "aria-current",
            "page",
          );
          await expect(
            page.getByRole("heading", { name: label, exact: true, level: 1 }),
          ).toBeVisible();
        }
        if (scope === "namespace") {
          const add = page
            .getByRole("button", { name: "Add calendar", exact: true })
            .and(page.locator('[aria-haspopup="dialog"]'));
          await add.click();
          const form = page.getByRole("dialog", {
            name: "Add calendar",
            exact: true,
          });
          await form
            .getByRole("button", { name: "Add calendar", exact: true })
            .click();
          await expect(form.getByLabel("Calendar name")).toBeFocused();
          await form
            .getByRole("button", { name: "Cancel", exact: true })
            .click();
          await expect(add).toBeFocused();
          await add.click();
          await form.getByLabel("Calendar name").fill("Community events");
          await form
            .getByRole("button", { name: "Add calendar", exact: true })
            .click();
          const remove = page.getByRole("button", {
            name: "Remove Community events",
            exact: true,
          });
          await remove.click();
          const confirm = page.getByRole("alertdialog", {
            name: "Remove Community events?",
            exact: true,
          });
          await confirm
            .getByRole("button", { name: "Cancel", exact: true })
            .click();
          await expect(remove).toBeFocused();
          await remove.click();
          await confirm
            .getByRole("button", { name: "Remove calendar", exact: true })
            .click();
          await expect(remove).toHaveCount(0);
          await page
            .getByRole("button", { name: "Reconnect", exact: true })
            .press("Enter");
          await expect(
            page.getByRole("button", {
              name: "Remove Release dates",
              exact: true,
            }),
          ).toBeFocused();
        }
        const payload = page.locator("#fixture");
        const renderedReads = await payload.getAttribute("data-page-reads");
        await shell.usePhone();
        await expect(page.locator("[data-compact] h1")).toHaveText(label);
        await shell.openSettingsIndex();
        await expect(shell.settingsIndexEntry(label)).toBeVisible();
        await expect(shell.settingsIndexEntry(label)).toHaveAttribute(
          "aria-current",
          "page",
        );
        await shell.settingsIndexEntry(label).click();
        if (scope === "namespace") {
          hostRun.backend.set({ settingsPermission: false });
          await page.setViewportSize({ width: 1280, height: 800 });
          await page.reload();
          await expect(
            page.getByRole("heading", {
              name: "Language and region",
              exact: true,
              level: 1,
            }),
          ).toBeVisible();
          await expect(shell.settingsItem(label)).toHaveCount(0);
          await expect(shell.currentSettingsItem()).toHaveCount(0);
          await expect(shell.settingsItem("Members")).toBeVisible();
          hostRun.backend.set({ settingsCore: false });
          await page.reload();
          await expect(page.locator("h1")).toHaveText("Language and region");
          await expect(
            page.getByRole("navigation", { name: "Settings", exact: true }),
          ).toHaveCount(0);
          hostRun.backend.set({ settingsAccess: false });
          await page.reload();
          await expectGenericPage(page);
          await expect(page.getByRole("main")).toHaveCount(1);
        } else {
          // The same-address refresh must finish before measuring reads for the revoked page.
          await expect(payload).not.toHaveAttribute(
            "data-page-reads",
            renderedReads ?? "",
          );
          const before = hostRun.backend.counts.payload;
          hostRun.backend.set({ page: false });
          await page.reload();
          await expectLinkNotice(page);
          await expect(page.getByRole("main")).toHaveCount(1);
          expect(hostRun.backend.counts.payload).toBe(before);
          await shell.openSettingsIndex();
          await expect(shell.settingsIndexEntry(label)).toHaveCount(0);
        }
      },
    );
  }
  settingsTest(
    "web/host-settings/reads: Keep the frame when a Settings layout read fails",
    async ({ target, discovery, hostRun, signIn }) => {
      const org = await target.makeOrg(1);
      const { page } = await signIn(org, personAt(org, 0));
      await page.goto(discovery.bases.web + "/help");
      await new Shell(page, discovery.bases.web).openAccountMenu();
      await page.keyboard.press("Escape");
      hostRun.backend.set({ discoveryUnavailable: true });
      await page.getByRole("link", { name: "Profile", exact: true }).click();
      await expect(
        page.getByRole("heading", {
          name: "Lorebay couldn’t load this page",
          exact: true,
        }),
      ).toBeVisible();
      await expect(page.getByRole("main")).toHaveCount(1);
      await expect(
        new Shell(page, discovery.bases.web).areaLink("Reports"),
      ).toBeVisible();
    },
  );
});

const prefixTest = test.extend({
  variant: "settings",
  webPrefix: "/sample-team",
});
prefixTest.describe("mounted web base", () => {
  prefixTest.use({ extraHTTPHeaders: { "x-fixture-prefix": "1" } });
  prefixTest(
    "web/host-settings/navigation: Match based links and decoded sections without confusing scopes",
    async ({ target, discovery, signIn }) => {
      const org = await target.makeOrg(1);
      const { page } = await signIn(org, personAt(org, 0));
      const shell = new Shell(page, discovery.bases.web);
      await page.goto(discovery.bases.web + `/${org.slug}/settings/calendars`);
      await expect(
        page.getByRole("heading", { name: "Calendars", exact: true, level: 1 }),
      ).toBeVisible();
      await expect(shell.settingsItem("Calendars")).toHaveAttribute(
        "aria-current",
        "page",
      );
      await shell.settingsItem("Working hours").click();
      await expect(page).toHaveURL(
        discovery.bases.web + "/settings/working-hours",
      );
      await expect(
        page.getByRole("heading", {
          name: "Working hours",
          exact: true,
          level: 1,
        }),
      ).toBeVisible();
      await expect(shell.settingsItem("Working hours")).toHaveAttribute(
        "aria-current",
        "page",
      );
    },
  );
});

const outsideSettingsTest = test.extend({ variant: "any", webPrefix: "/app" });
outsideSettingsTest(
  "web/host-settings/access: Admit a signed-out namespace page after the web prefix is stripped",
  async ({ discovery, page, hostRun }) => {
    await page.goto(
      new URL(discovery.bases.web).origin + "/sample-team/settings/calendars",
    );
    await expect(
      page.getByRole("heading", { name: "Directory", exact: true }),
    ).toBeVisible();
    await new Shell(page, discovery.bases.web).expectNone();
    expect(hostRun.backend.counts.namespace).toBe(0);
  },
);
