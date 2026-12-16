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
  await expect(shell.areaLink("Host page")).toBeVisible();
  await expect(shell.areaLink("fixture_handler")).toHaveCount(0);
  const palette = await shell.searchPages("Host page");
  await expect(
    palette.getByRole("option", { name: /Host page/u }),
  ).toBeVisible();
  await palette.getByRole("combobox").fill("fixture_handler");
  await expect(
    palette.getByRole("option", { name: /fixture_handler/u }),
  ).toHaveCount(0);
  await shell.closeSearch();
  await shell.usePhone();
  await expect(shell.phoneLink("Host page")).toBeVisible();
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
  const counter = page.getByText(/^Page reads: \d+$/u);
  await expect(counter).toHaveText(/^Page reads: \d+$/u);
  const before = await counter.textContent();
  await expect.poll(() => hostRun.backend.streams.size).toBeGreaterThan(0);
  hostRun.backend.audit();
  await expect(counter).not.toHaveText(before ?? "");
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
    page.getByRole("link", { name: "Host surface off", exact: true }),
  ).toBeVisible();
  expect(hostRun.backend.counts.extra).toBe(0);
  hostRun.backend.set({ extra: true });
  await page.reload();
  await expect(
    page.getByRole("link", { name: "Host surface on", exact: true }),
  ).toBeVisible();
  await expect(page.getByText("Extra reads: 1", { exact: true })).toBeVisible();
  expect(hostRun.backend.counts.extra).toBe(1);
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
      page.getByRole("menuitemradio", { name: /^Helper/u }),
    ).toHaveCount(released ? 1 : 0);
    await page.keyboard.press("Escape");
  }
  hostRun.backend.set({ extra: false });
  await page.goto(discovery.bases.web + "/help?roles=filter");
  const roleFilter = page.getByRole("combobox", {
    name: "Filter by role, Helper",
    exact: true,
  });
  await expect(roleFilter).toHaveText("Helper");
  await roleFilter.click();
  await page.getByRole("option", { name: "All roles", exact: true }).click();
  await page
    .getByRole("combobox", { name: "Filter by role, All roles", exact: true })
    .click();
  await expect(
    page.getByRole("option", { name: "Helper", exact: true }),
  ).toHaveCount(0);
  await page.keyboard.press("Escape");
  await new Shell(page, discovery.bases.web).usePhone();
  await page.goto(discovery.bases.web + "/help?roles=filter&phone=1");
  await page.getByRole("button", { name: "Filters · 1", exact: true }).click();
  await expect(
    page.getByRole("button", { name: "Remove Role: Helper", exact: true }),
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
        page.getByRole("heading", { name: "Host page", exact: true }),
      ).toBeVisible();
    },
  );
});
for (const variant of ["signed_out", "permission"] as const) {
  const audienceTest = test.extend({ variant });
  audienceTest.describe(variant, () => {
    audienceTest(
      `web/host-pages/access: Refuse ${variant === "signed_out" ? "a signed-in reader of a signed-out page" : "a reader without the permission"}`,
      async ({ target, discovery, hostRun, signIn }) => {
        const org = await target.makeOrg(1);
        const { page } = await signIn(org, personAt(org, 0));
        await page.goto(discovery.bases.web + "/help");
        await expectGenericPage(page);
        expect(hostRun.backend.counts.payload).toBe(0);
      },
    );
  });
}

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
      await page.goto(discovery.bases.web + "/settings/fixture");
      const shell = new Shell(page, discovery.bases.web);
      await expect(shell.areaLink("Host page")).toBeVisible();
      await expect(shell.areaLink("Host surface off")).toBeVisible();
      const palette = await shell.searchPages("Host page");
      await expect(
        palette.getByRole("option", { name: /Host page/u }),
      ).toBeVisible();
      await shell.closeSearch();
      await shell.usePhone();
      await expect(shell.phoneLink("Host page")).toBeVisible();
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
      await page.goto(discovery.bases.web + "/settings/fixture");
      await expect(
        page.getByRole("heading", { name: "Host page", exact: true }),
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
        page.getByRole("heading", { name: "Host page", exact: true }),
      ).toBeVisible();
      await page
        .getByRole("button", { name: "First space", exact: true })
        .click();
      await page
        .getByRole("menuitemradio", { name: "Second space", exact: true })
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
            ? "/settings/fixture"
            : `/${org.slug}/settings/fixture`;
        const label = scope === "personal" ? "Host personal" : "Host namespace";
        const shell = new Shell(page, discovery.bases.web);
        await page.goto(discovery.bases.web + path);
        await expect(page.getByRole("main")).toHaveCount(1);
        await expect(shell.settingsItem(label)).toHaveAttribute(
          "aria-current",
          "page",
        );
        await expect(
          page.getByRole("heading", { name: label, exact: true }),
        ).toBeVisible();
        if (scope === "personal") {
          await page.goto(discovery.bases.web + "/settings/other");
          await expect(
            page.getByRole("heading", {
              name: "Unlisted section",
              exact: true,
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
            page.getByRole("heading", { name: label, exact: true }),
          ).toBeVisible();
        }
        await shell.usePhone();
        await expect(
          page.getByText("Compact section", { exact: true }),
        ).toBeVisible();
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
              name: "Unlisted section",
              exact: true,
            }),
          ).toBeVisible();
          await expect(shell.settingsItem(label)).toHaveCount(0);
          await expect(shell.currentSettingsItem()).toHaveCount(0);
          hostRun.backend.set({ settingsAccess: false });
          await page.reload();
          await expectGenericPage(page);
          await expect(page.getByRole("main")).toHaveCount(1);
        } else {
          const before = hostRun.backend.counts.payload;
          hostRun.backend.set({ page: false });
          await page.reload();
          await expectLinkNotice(page);
          await expect(page.getByRole("main")).toHaveCount(1);
          expect(hostRun.backend.counts.payload).toBe(before);
          await shell.openSettingsMe();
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
          name: "Lorebay couldn't load this page",
          exact: true,
        }),
      ).toBeVisible();
      await expect(page.getByRole("main")).toHaveCount(1);
      await expect(
        new Shell(page, discovery.bases.web).areaLink("Host surface off"),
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
      await page.goto(discovery.bases.web + `/${org.slug}/settings/fixture`);
      await expect(
        page.getByRole("heading", { name: "Host namespace", exact: true }),
      ).toBeVisible();
      await expect(shell.settingsItem("Host namespace")).toHaveAttribute(
        "aria-current",
        "page",
      );
      await shell.settingsItem("Host personal").click();
      await expect(page).toHaveURL(discovery.bases.web + "/settings/fixture");
      await expect(
        page.getByRole("heading", { name: "Host personal", exact: true }),
      ).toBeVisible();
      await expect(shell.settingsItem("Host personal")).toHaveAttribute(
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
      new URL(discovery.bases.web).origin + "/sample-team/settings/fixture",
    );
    await expect(
      page.getByRole("heading", { name: "Host page", exact: true }),
    ).toBeVisible();
    await new Shell(page, discovery.bases.web).expectNone();
    expect(hostRun.backend.counts.namespace).toBe(0);
  },
);
