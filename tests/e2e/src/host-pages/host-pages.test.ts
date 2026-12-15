import {
  expect,
  expectGenericPage,
  expectLinkNotice,
  isSignInFor,
  personAt,
  Shell,
} from "../index";
import type { Page, TestInfo } from "@playwright/test";
import { test } from "./fixture";

async function search(page: Page) {
  const menu = await new Shell(
    page,
    new URL(page.url()).origin,
  ).openAccountMenu();
  await page.keyboard.press("Escape");
  await expect(menu).toBeHidden();
  await page.keyboard.press("Control+k");
  const dialog = page.getByRole("dialog", { name: "Search", exact: true });
  await expect(dialog).toBeVisible();
  return dialog;
}
async function screens(page: Page, info: TestInfo, name: string) {
  for (const theme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme: theme });
    await page.screenshot({
      path: info.outputPath(`${name}-${theme}.png`),
      animations: "disabled",
    });
  }
}

for (const signedIn of [true, false]) {
  test(`web/host-pages/access: Refuse an unreleased page ${signedIn ? "signed in" : "signed out"}`, async ({
    target,
    hostRun,
    page,
    signIn,
  }) => {
    const org = await target.makeOrg(1);
    const reader = signedIn ? (await signIn(org, personAt(org, 0))).page : page;
    hostRun.backend.set({ page: false });
    const address = new URL("/help", hostRun.web);
    await reader.goto(address.href);
    if (signedIn) await expectLinkNotice(reader);
    else
      await reader.waitForURL((url) => isSignInFor(url, hostRun.web, address));
    expect(hostRun.backend.counts.payload).toBe(0);
  });
}

test("web/host-pages/navigation: List a host page in the rail, phone and filtered search", async ({
  target,
  hostRun,
  signIn,
}, info) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  await page.goto(hostRun.web + "/help");
  const shell = new Shell(page, hostRun.web);
  await shell.expectNamespace(org.name);
  await expect(
    page
      .getByRole("navigation", { name: "Areas", exact: true })
      .getByRole("link", { name: "Host page", exact: true }),
  ).toBeVisible();
  const palette = await search(page);
  await palette.getByRole("combobox").fill("Host page");
  await expect(
    palette.getByRole("option", { name: /Host page/u }),
  ).toBeVisible();
  await expect(
    palette.getByText("fixture_handler", { exact: true }),
  ).toHaveCount(0);
  await page.keyboard.press("Escape");
  await screens(page, info, "rail-desktop");
  await page.setViewportSize({ width: 400, height: 800 });
  await expect(
    page
      .getByRole("navigation", { name: "Phone navigation", exact: true })
      .getByRole("link", { name: "Host page", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("link", { name: "fixture_handler", exact: true }),
  ).toHaveCount(0);
  await screens(page, info, "rail-phone");
});

test("web/host-pages/live: Refresh a host page on its declared hint", async ({
  target,
  hostRun,
  signIn,
}) => {
  hostRun.backend.set({ live: true });
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  await page.goto(hostRun.web + "/help");
  const counter = page.getByTestId("fixture-counter");
  await expect(counter).toHaveText(/\d+/u);
  const before = await counter.textContent();
  await expect.poll(() => hostRun.backend.streams.size).toBeGreaterThan(0);
  hostRun.backend.audit();
  await expect(counter).not.toHaveText(before ?? "");
});

test("web/host-pages/surfaces: Expose host releases to a fill and a guarded read", async ({
  target,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  await page.goto(hostRun.web + "/help");
  await expect(
    page.getByRole("link", { name: "Host surface off", exact: true }),
  ).toBeVisible();
  expect(hostRun.backend.counts.extra).toBe(0);
  hostRun.backend.set({ extra: true });
  await page.reload();
  await expect(
    page.getByRole("link", { name: "Host surface on", exact: true }),
  ).toBeVisible();
  await expect(page.getByTestId("fixture-extra")).toHaveText("1");
  expect(hostRun.backend.counts.extra).toBe(1);
});

test("web/host-pages/roles: Offer a host role only while released", async ({
  target,
  hostRun,
  signIn,
}, info) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  for (const released of [false, true]) {
    hostRun.backend.set({ extra: released });
    await page.goto(hostRun.web + "/help?roles=1");
    await page.getByRole("button", { name: /^Role for /u }).click();
    await expect(
      page.getByRole("menuitemradio", { name: /^Helper/u }),
    ).toHaveCount(released ? 1 : 0);
    await page.setViewportSize({ width: 1280, height: 900 });
    await screens(
      page,
      info,
      released ? "role-on-desktop" : "role-off-desktop",
    );
    await page.setViewportSize({ width: 400, height: 800 });
    await screens(page, info, released ? "role-on-phone" : "role-off-phone");
    await page.keyboard.press("Escape");
  }
});

test("web/host-pages/access: Refuse an unknown gate ID", async ({
  target,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  await page.goto(hostRun.web + "/help?unknown=1");
  await expectGenericPage(page);
  expect(hostRun.backend.counts.payload).toBe(0);
});

const publicTest = test.extend({ variant: "any" });
publicTest.describe("public audience", () => {
  publicTest(
    "web/host-pages/access: Serve an any page signed out",
    async ({ hostRun, page }) => {
      await page.goto(hostRun.web + "/help");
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
      async ({ target, hostRun, signIn }) => {
        const org = await target.makeOrg(1);
        const { page } = await signIn(org, personAt(org, 0));
        await page.goto(hostRun.web + "/help");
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
    async ({ target, hostRun, signIn }) => {
      const org = await target.makeOrg(1);
      const { page } = await signIn(org, personAt(org, 0));
      await page.goto(hostRun.web + "/settings/profile");
      await expectLinkNotice(page);
    },
  );
});

const modeTest = test.extend({ variant: "mode" });
modeTest.describe("nav mode", () => {
  modeTest(
    "web/host-pages/navigation: List and redirect a host page in a nav mode",
    async ({ target, hostRun, signIn }) => {
      const org = await target.makeOrg(1);
      const { page } = await signIn(org, personAt(org, 0));
      await page.goto(hostRun.web + "/settings/fixture");
      await expect(
        page
          .getByRole("navigation", { name: "Areas", exact: true })
          .getByRole("link", { name: "Host page", exact: true }),
      ).toBeVisible();
      const palette = await search(page);
      await palette.getByRole("combobox").fill("Host page");
      await expect(
        palette.getByRole("option", { name: /Host page/u }),
      ).toBeVisible();
      await page.keyboard.press("Escape");
      await page.setViewportSize({ width: 400, height: 800 });
      await expect(
        page
          .getByRole("navigation", { name: "Phone navigation", exact: true })
          .getByRole("link", { name: "Host page", exact: true }),
      ).toBeVisible();
      hostRun.backend.set({ redirect: true });
      await page.reload();
      await expect(page).toHaveURL(hostRun.web + "/settings/profile");
      await expectLinkNotice(page);
    },
  );
  modeTest(
    "web/host-pages/navigation: Ignore an unknown nav entry",
    async ({ target, hostRun, signIn }) => {
      const org = await target.makeOrg(1);
      const { page } = await signIn(org, personAt(org, 0));
      hostRun.backend.set({ unknown: true });
      await page.goto(hostRun.web + "/settings/fixture");
      await expect(
        page.getByRole("heading", { name: "Host page", exact: true }),
      ).toBeVisible();
      await expect(
        page.getByRole("link", { name: "unknown_fixture", exact: true }),
      ).toHaveCount(0);
    },
  );
});
