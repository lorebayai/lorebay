import type {
  BrowserContext,
  BrowserContextOptions,
  Locator,
  Page,
} from "@playwright/test";

import { expect, isSignInFor, personAt } from "../index";
import { test as base } from "./fixture";
import { secondStepFixture } from "./second-step-backend";

const test = base.extend({ variant: "second-step" });
const codeLabel = "Code from your authenticator app";
const settings = "/settings/security";
const arrived = `${settings}?namespace=sample-team`;

function secondStepAddress(web: string): string {
  return `${web}/sign-in/second-step?next=${encodeURIComponent(settings)}`;
}

async function fillCode(scope: Page | Locator, label: string, code: string) {
  await scope.getByLabel(label, { exact: true }).fill(code);
}

async function useBackupCode(page: Page) {
  await page.getByRole("link", { name: "Use a backup code" }).click();
  await fillCode(page, "Backup code", secondStepFixture.backupCode);
  await page.getByRole("button", { name: "Continue" }).click();
}

test("web/account/accounts: Turn on two step sign in, replace its codes and turn it off", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  await page.goto(discovery.bases.web + settings);
  const dialog = page.getByRole("dialog").or(page.getByRole("alertdialog"));
  const codes = dialog.getByRole("list", { name: "10 backup codes" });
  await page.getByRole("button", { name: "Set up" }).click();
  await expect(
    dialog.getByRole("img", { name: "Authenticator setup QR code" }),
  ).toBeVisible();
  await dialog.getByRole("button", { name: "Continue" }).click();
  const input = dialog.getByLabel(codeLabel, { exact: true });
  await expect(input).toBeFocused();
  await expect(dialog.getByRole("alert")).toHaveCount(0);
  await dialog.getByRole("button", { name: "Turn on" }).click();
  await expect(dialog.getByRole("alert")).toHaveText("Type all 6 digits");
  expect(hostRun.backend.counts.finishSetup).toBe(0);

  for (let attempt = 1; attempt <= 2; attempt++) {
    await input.fill("000000");
    await expect(dialog.getByRole("alert")).toHaveText(
      "That code didn't work. Enter the newest code from your app.",
    );
    await expect(input).toBeFocused();
    await expect(input).toHaveValue("");
    await expect(input).toHaveAccessibleDescription(/That code didn't work/u);
    expect(hostRun.backend.counts.finishSetup).toBe(attempt);
  }

  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.evaluate(() => navigator.clipboard.writeText("246 810"));
  await input.press("Control+v");
  await expect(codes).toContainText(secondStepFixture.codes[0] ?? "");
  expect(hostRun.backend.counts.finishSetup).toBe(3);
  await page.keyboard.press("Escape");
  await page.mouse.click(5, 5);
  await expect(codes).toBeVisible();
  await dialog.getByRole("button", { name: "I saved them" }).click();
  await expect(
    dialog.getByRole("heading", { name: "Two-step sign-in is on" }),
  ).toBeVisible();
  await expect(codes).toHaveCount(0);
  await dialog.getByRole("button", { name: "Done", exact: true }).click();
  await expect(page.getByText("On since Nov 19")).toBeVisible();
  await expect(page.getByText("10 of 10 left")).toBeVisible();

  await page.getByRole("button", { name: "New codes" }).click();
  await fillCode(dialog, codeLabel, secondStepFixture.code);
  await dialog.getByRole("button", { name: "Make new backup codes" }).click();
  await expect(codes).toContainText(secondStepFixture.newCodes[0] ?? "");
  await dialog.getByRole("button", { name: "Download" }).click();
  await dialog.getByRole("button", { name: "I saved them" }).click();
  await expect(codes).toHaveCount(0);

  await page.getByRole("button", { name: "Remove" }).click();
  await fillCode(dialog, codeLabel, secondStepFixture.code);
  await dialog.getByRole("button", { name: "Remove two-step sign-in" }).click();
  await expect(page.getByRole("button", { name: "Set up" })).toBeVisible();
});

test("web/account/accounts: Finish a held session with a code and land on the page asked for", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  hostRun.backend.set({ secondStep: "on" });
  const web = discovery.bases.web;
  await page.context().addCookies([
    {
      name: "__Host-lorebay-fresh",
      value: "challenge-token",
      domain: new URL(web).hostname,
      path: "/",
      secure: true,
      httpOnly: true,
    },
    {
      name: "__Host-lorebay-language",
      value: "qaa",
      domain: new URL(web).hostname,
      path: "/",
      secure: true,
      httpOnly: true,
    },
  ]);
  await page.goto(secondStepAddress(web));
  expect(
    (await page.context().cookies(web)).find(
      ({ name }) => name === "__Host-lorebay-language",
    ),
  ).toBeDefined();
  await fillCode(page, "Authenticator code", secondStepFixture.code);
  await page.waitForURL(web + arrived);
  expect(
    (await page.context().cookies(web)).find(
      ({ name }) => name === "__Host-lorebay-fresh",
    ),
  ).toBeUndefined();
  expect(
    (await page.context().cookies(web)).find(
      ({ name }) => name === "__Host-lorebay-language",
    ),
  ).toBeUndefined();

  hostRun.backend.set({ secondStep: "on" });
  await page.context().addCookies([
    {
      name: "__Host-lorebay-language",
      value: "qaa",
      domain: new URL(web).hostname,
      path: "/",
      secure: true,
      httpOnly: true,
    },
  ]);
  await page.goto(
    discovery.bases.web +
      "/sign-in/second-step?next=" +
      encodeURIComponent(settings),
  );
  await page.getByRole("link", { name: "Use a backup code" }).click();
  await fillCode(page, "Backup code", secondStepFixture.backupCode);
  // The store passes the session while the form is open, then sends it back to the step.
  hostRun.backend.set({ secondStep: "passed" });
  await page.getByRole("button", { name: "Continue" }).click();
  await page.waitForURL(discovery.bases.web + arrived);
  expect(
    (await page.context().cookies(web)).find(
      ({ name }) => name === "__Host-lorebay-language",
    ),
  ).toBeUndefined();
});

test("web/account/accounts: Set up a new authenticator after a backup code", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  const web = discovery.bases.web;
  hostRun.backend.set({ secondStep: "on" });
  await page.context().addCookies([
    {
      name: "__Host-lorebay-language",
      value: "qaa",
      domain: new URL(web).hostname,
      path: "/",
      secure: true,
      httpOnly: true,
    },
  ]);
  await page.goto(secondStepAddress(web));
  await useBackupCode(page);
  await page.getByRole("button", { name: /Continue/u }).click();
  await fillCode(page, codeLabel, secondStepFixture.code);
  await expect(
    page.getByRole("list", { name: "10 backup codes" }),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: /^Language:/ })).toHaveCount(0);
  expect(
    (await page.context().cookies(web)).find(
      ({ name }) => name === "__Host-lorebay-language",
    ),
  ).toBeUndefined();
  await page.getByRole("link", { name: "I saved them" }).click();
  await page.waitForURL(web + arrived);
});

test("web/account/accounts: Return to an unfinished setup without another backup code", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  hostRun.backend.set({ secondStep: "on" });
  await page.goto(secondStepAddress(discovery.bases.web));
  await useBackupCode(page);
  const qr = page.getByRole("img", { name: "Authenticator setup QR code" });
  await expect(qr).toBeVisible();

  await page.goto(discovery.bases.web + "/help");
  await page.goto(secondStepAddress(discovery.bases.web));
  await expect(qr).toBeVisible();
  await expect(page.getByLabel("Authenticator code")).toHaveCount(0);
});

test("web/account/accounts: Count a refused sign-in as signed out on the second step", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  hostRun.backend.set({ refusal: "auth.unauthorized" });
  const web = discovery.bases.web;
  await page.goto(secondStepAddress(web));
  await page.waitForURL((url) => isSignInFor(url, web, new URL(settings, web)));
});

test("web/account/accounts: Take no second-step code from a refused sign-in", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  hostRun.backend.set({ secondStep: "on" });
  const web = discovery.bases.web;
  const step = new URL(secondStepAddress(web));
  await page.goto(step.href);
  await expect(page.getByLabel("Authenticator code")).toBeVisible();
  hostRun.backend.set({ refusal: "auth.unauthorized" });
  await fillCode(page, "Authenticator code", secondStepFixture.code);
  await page.waitForURL((url) => isSignInFor(url, web, step));
});

const lockStart = new Date("2026-11-20T07:55:00Z");
const retryAt = "2026-11-20T08:00:01Z";
const localRetry = /Nov 20.*12:01 AM/u;

async function inPacificZone(
  page: Page,
  openContext: (
    storage: Awaited<ReturnType<BrowserContext["storageState"]>>,
    options: BrowserContextOptions,
  ) => Promise<BrowserContext>,
) {
  const context = await openContext(await page.context().storageState(), {
    timezoneId: "America/Los_Angeles",
  });
  const pacific = await context.newPage();
  await pacific.clock.install({ time: lockStart });
  return pacific;
}

test("web/account/accounts: Keep settings setup locked until its start deadline", async ({
  target,
  discovery,
  hostRun,
  signIn,
  openContext,
}) => {
  const org = await target.makeOrg(1);
  const page = await inPacificZone(
    (await signIn(org, personAt(org, 0))).page,
    openContext,
  );
  await page.goto(discovery.bases.web + settings);
  hostRun.backend.set({ secondStepLock: { retryAt } });
  const start = page.getByRole("button", { name: "Set up", exact: true });
  await start.click();
  await expect(start).toBeDisabled();
  const notice = page.getByText(localRetry);
  await expect(notice).toBeVisible();
  expect(hostRun.backend.counts.startSetup).toBe(1);

  await page.setViewportSize({ width: 390, height: 667 });
  const phoneStart = page.getByRole("button", { name: /Two-step sign-in/u });
  await expect(phoneStart).toBeDisabled();
  await phoneStart.dispatchEvent("click");
  expect(hostRun.backend.counts.startSetup).toBe(1);
  hostRun.backend.set({ secondStepLock: undefined });
  await page.clock.fastForward(301_000);
  await expect(notice).toHaveCount(0);
  await phoneStart.click();
  await expect(page.getByRole("dialog").getByRole("img")).toBeVisible();
  expect(hostRun.backend.counts.startSetup).toBe(2);
});

test("web/account/accounts: Keep recovery setup locked until its start deadline", async ({
  target,
  discovery,
  hostRun,
  signIn,
  openContext,
}) => {
  const org = await target.makeOrg(1);
  const page = await inPacificZone(
    (await signIn(org, personAt(org, 0))).page,
    openContext,
  );
  hostRun.backend.set({ secondStep: "backup", secondStepLock: { retryAt } });
  await page.goto(secondStepAddress(discovery.bases.web));
  const notice = page.getByText(localRetry);
  await expect(notice).toBeVisible();
  const start = page.getByRole("button", { name: "Set up authenticator" });
  await expect(start).toBeDisabled();
  await start.evaluate((button: HTMLButtonElement) =>
    button.form?.requestSubmit(),
  );
  expect(hostRun.backend.counts.startSetup).toBe(1);

  hostRun.backend.set({ secondStepLock: undefined });
  await page.clock.fastForward(301_000);
  await expect(notice).toHaveCount(0);
  await start.click();
  await expect(
    page.getByRole("img", { name: "Authenticator setup QR code" }),
  ).toBeVisible();
  expect(hostRun.backend.counts.startSetup).toBe(2);
});

test("web/account/accounts: Retry a refused recovery setup without JavaScript", async ({
  target,
  discovery,
  hostRun,
  signIn,
  openContext,
}) => {
  const org = await target.makeOrg(1);
  const signedIn = await signIn(org, personAt(org, 0));
  const context = await openContext(
    await signedIn.page.context().storageState(),
    { javaScriptEnabled: false },
  );
  const page = await context.newPage();
  hostRun.backend.set({ secondStep: "backup", secondStepLock: { retryAt } });
  await page.goto(secondStepAddress(discovery.bases.web));
  const start = page.getByRole("button", { name: "Set up authenticator" });
  await start.click();
  const notice = page.getByText(/Too many tries/u);
  await expect(notice).toBeVisible();
  await expect(start).toBeEnabled();
  await start.click();
  await expect(notice).toBeVisible();
  expect(hostRun.backend.counts.startSetup).toBe(2);

  hostRun.backend.set({ secondStepLock: undefined });
  await start.click();
  await expect(
    page.getByRole("img", { name: "Authenticator setup QR code" }),
  ).toBeVisible();
  expect(hostRun.backend.counts.startSetup).toBe(3);
});

test("web/account/accounts: Announce a password change while authenticator setup is locked", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  await page.goto(discovery.bases.web + settings);
  hostRun.backend.set({ secondStepLock: {} });
  const start = page.getByRole("button", { name: "Set up", exact: true });
  await start.click();
  const notice = page
    .getByRole("group", { name: "Two-step sign-in" })
    .getByRole("status")
    .filter({ hasText: "Too many tries. Try again later." });
  await expect(notice).toBeVisible();

  await page.getByRole("button", { name: "Change password" }).click();
  const dialog = page.getByRole("dialog");
  await dialog
    .getByLabel("New password", { exact: true })
    .fill("another-good-password");
  await dialog
    .getByRole("button", { name: "Change password", exact: true })
    .click();
  const confirmation = page.getByText(
    "Password changed. Other browsers are signed out.",
  );
  await expect(confirmation).toBeVisible();
  await expect(confirmation).toBeFocused();
  await expect(notice).toBeVisible();
  await expect(start).toBeDisabled();
});

test("web/account/accounts: Unlock settings setup at the server deadline with the same key", async ({
  target,
  discovery,
  hostRun,
  signIn,
  openContext,
}) => {
  const org = await target.makeOrg(1);
  const page = await inPacificZone(
    (await signIn(org, personAt(org, 0))).page,
    openContext,
  );
  const dialog = page.getByRole("dialog");
  await page.goto(discovery.bases.web + settings);
  await page.getByRole("button", { name: "Set up" }).click();
  await dialog.getByRole("button", { name: "Can’t scan it?" }).click();
  const setupKey = await dialog.locator("code").innerText();
  await dialog.getByRole("button", { name: "Continue" }).click();
  hostRun.backend.set({ secondStepLock: { retryAt } });
  const input = dialog.getByLabel(codeLabel);
  await input.fill("000000");
  await expect(
    dialog.getByRole("heading", { name: /Try again at/u }),
  ).toHaveText(localRetry);
  await expect(input).toHaveCount(0);

  hostRun.backend.set({ secondStepLock: undefined });
  await page.clock.fastForward(301_000);
  await expect(input).toBeFocused();
  await expect(input).toHaveValue("");
  await dialog.getByRole("button", { name: "Back", exact: true }).click();
  await expect(dialog.locator("code")).toHaveText(setupKey);
  expect(hostRun.backend.counts.startSetup).toBe(1);
  expect(hostRun.backend.counts.finishSetup).toBe(1);
});

test("web/account/accounts: Show a lock without a time when replacing backup codes", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  hostRun.backend.set({ secondStep: "on", secondStepLock: {} });
  await page.goto(discovery.bases.web + settings);
  await page.getByRole("button", { name: "New codes" }).click();
  const dialog = page.getByRole("dialog").or(page.getByRole("alertdialog"));
  await fillCode(dialog, codeLabel, "000000");
  const replace = dialog.getByRole("button", { name: "Make new backup codes" });
  await replace.click();
  await expect(
    dialog.getByText("Too many tries. Try again later."),
  ).toBeVisible();
  await expect(replace).toBeDisabled();
});

test("web/account/accounts: Unlock recovery setup without submitting the old code", async ({
  target,
  discovery,
  hostRun,
  signIn,
  openContext,
}) => {
  const org = await target.makeOrg(1);
  const page = await inPacificZone(
    (await signIn(org, personAt(org, 0))).page,
    openContext,
  );
  hostRun.backend.set({ secondStep: "on" });
  await page.goto(secondStepAddress(discovery.bases.web));
  await useBackupCode(page);
  await page.getByRole("button", { name: "Continue", exact: true }).click();
  const input = page.getByLabel(codeLabel);
  const alert = page.getByRole("main").getByRole("alert");
  await expect(input).toBeFocused();
  await expect(alert).toHaveCount(0);
  await page.getByRole("button", { name: "Turn on" }).click();
  await expect(alert).toHaveText("Type all 6 digits");
  expect(hostRun.backend.counts.finishSetup).toBe(0);
  hostRun.backend.set({ secondStepLock: { retryAt } });
  await input.fill("000000");
  await expect(page.getByRole("heading", { name: /Try again at/u })).toHaveText(
    localRetry,
  );
  expect(hostRun.backend.counts.finishSetup).toBe(1);

  hostRun.backend.set({ secondStepLock: undefined });
  await page.clock.fastForward(301_000);
  await expect(input).toBeFocused();
  await expect(input).toHaveValue("");
  expect(hostRun.backend.counts.startSetup).toBe(1);
  expect(hostRun.backend.counts.finishSetup).toBe(1);
  await input.fill(secondStepFixture.code);
  await expect(page.getByRole("link", { name: "I saved them" })).toBeVisible();
});

test("web/account/accounts: Show a held sign-in lock before the code form", async ({
  target,
  discovery,
  hostRun,
  signIn,
  openContext,
}) => {
  const org = await target.makeOrg(1);
  const page = await inPacificZone(
    (await signIn(org, personAt(org, 0))).page,
    openContext,
  );
  hostRun.backend.set({ secondStep: "on", secondStepLock: { retryAt } });
  await page.goto(secondStepAddress(discovery.bases.web));
  const input = page.getByLabel("Authenticator code", { exact: true });
  await input.fill(secondStepFixture.code);
  await expect(page.getByText(/Too many tries\. Try again at/u)).toHaveText(
    localRetry,
  );
  await expect(input).toHaveCount(0);

  hostRun.backend.set({ secondStepLock: undefined });
  await page.clock.fastForward(301_000);
  await expect(input).toHaveValue("");
  await input.fill(secondStepFixture.code);
  await page.waitForURL(discovery.bases.web + arrived);
});

test("web/account/accounts: Finish and refresh a setup without backup codes", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  hostRun.backend.set({ backupCodesOffered: false });
  await page.goto(discovery.bases.web + settings);
  await page.getByRole("button", { name: "Set up" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("Step 1 of 2")).toBeAttached();
  await dialog.getByRole("button", { name: "Continue" }).click();
  await expect(dialog.getByText("Step 2 of 2")).toBeAttached();
  await fillCode(dialog, codeLabel, secondStepFixture.code);
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(page.getByText("On since Nov 19")).toBeVisible();
  await expect(page.getByRole("button", { name: "New codes" })).toHaveCount(0);
});

test("web/account/accounts: Restore an authenticator without JavaScript", async ({
  target,
  discovery,
  hostRun,
  signIn,
  openContext,
}) => {
  const org = await target.makeOrg(1);
  const signedIn = await signIn(org, personAt(org, 0));
  const context = await openContext(
    await signedIn.page.context().storageState(),
    { javaScriptEnabled: false, viewport: { width: 390, height: 667 } },
  );
  const page = await context.newPage();
  hostRun.backend.set({ secondStep: "backup" });
  const web = discovery.bases.web;
  await page.goto(secondStepAddress(web));
  await page.getByRole("button", { name: "Set up authenticator" }).click();
  await expect(
    page.getByRole("img", { name: "Authenticator setup QR code" }),
  ).toBeVisible();
  await expect(page.locator("code")).toContainText("JBSW");
  const turnOn = page.getByRole("button", { name: "Turn on" });
  const back = page.getByRole("link", { name: "Back to sign in" });
  const primary = await turnOn.boundingBox();
  const secondary = await back.boundingBox();
  expect(primary?.width).toBe(secondary?.width);
  expect(primary?.height).toBeGreaterThanOrEqual(48);
  expect(primary?.y).toBeLessThan(secondary?.y ?? 0);
  await page.setViewportSize({ width: 1280, height: 900 });
  const desktopPrimary = await turnOn.boundingBox();
  const desktopSecondary = await back.boundingBox();
  expect(desktopSecondary?.x).toBeLessThan(desktopPrimary?.x ?? 0);
  expect(desktopSecondary?.y).toBe(desktopPrimary?.y);
  await fillCode(page, codeLabel, secondStepFixture.code);
  await turnOn.click();
  await expect(
    page.getByRole("list", { name: "10 backup codes" }),
  ).toBeVisible();
  await page.getByRole("link", { name: "I saved them" }).click();
  await page.waitForURL(web + arrived);
});

test("web/account/accounts: Keep a recovery code typed before hydration", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  hostRun.backend.set({ secondStep: "backup" });
  const chunks = "**/_next/static/chunks/**/*.js";
  const scripts = Promise.withResolvers<undefined>();
  await page.route(chunks, async (route) => {
    await scripts.promise;
    await route.continue();
  });
  try {
    await page.goto(secondStepAddress(discovery.bases.web), {
      waitUntil: "commit",
    });
    await page.getByRole("button", { name: "Set up authenticator" }).click();
    await fillCode(page, codeLabel, secondStepFixture.code);
  } finally {
    scripts.resolve(undefined);
  }
  await page.getByRole("button", { name: "Continue", exact: true }).click();
  await expect(page.getByLabel(codeLabel)).toHaveValue(secondStepFixture.code);
  expect(hostRun.backend.counts.finishSetup).toBe(0);
  await page.getByRole("button", { name: "Turn on" }).click();
  await expect(page.getByRole("link", { name: "I saved them" })).toBeVisible();
});

const plainTest = base.extend({ variant: "second-step-plain" });

plainTest(
  "web/account/accounts: A plain code waits for an explicit setup submit",
  async ({ target, discovery, hostRun, signIn }) => {
    const org = await target.makeOrg(1);
    const { page } = await signIn(org, personAt(org, 0));
    await page.goto(discovery.bases.web + settings);
    await page.getByRole("button", { name: "Set up" }).click();
    const dialog = page.getByRole("dialog");
    await dialog.getByRole("button", { name: "Continue" }).click();
    await expect(
      dialog.getByRole("heading", { name: "Enter the code" }),
    ).toBeVisible();
    const input = dialog.getByLabel(codeLabel);
    await expect(input).toHaveAccessibleDescription(
      /signs out your other browsers.*Enter the code from your authenticator app\./u,
    );
    await input.fill(secondStepFixture.code);
    expect(hostRun.backend.counts.finishSetup).toBe(0);
    await dialog.getByRole("button", { name: "Turn on" }).click();
    await expect(
      dialog.getByRole("button", { name: "I saved them" }),
    ).toBeVisible();
    expect(hostRun.backend.counts.finishSetup).toBe(1);
  },
);

test("web/account/accounts: Keep the entered code after a refusal or an unanswered recovery finish", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  hostRun.backend.set({ secondStep: "backup" });
  await page.goto(secondStepAddress(discovery.bases.web));
  await page.getByRole("button", { name: "Continue", exact: true }).click();
  const code = page.getByLabel(codeLabel);
  hostRun.backend.set({ setupFinish: "other" });
  await code.fill(secondStepFixture.code);
  const alert = page.getByRole("main").getByRole("alert");
  await expect(alert).toHaveText(
    "Sign in again before you change your authenticator.",
  );
  await expect(code).toHaveValue(secondStepFixture.code);
  hostRun.backend.set({ setupFinish: "no-answer" });
  await page.getByRole("button", { name: "Turn on", exact: true }).click();
  await expect(alert).toHaveText(
    "We didn’t hear back. The change may have gone through.",
  );
  await expect(code).toHaveValue(secondStepFixture.code);
  expect(hostRun.backend.counts.finishSetup).toBe(2);
});

test("web/account/accounts: A backup receipt stays open after a phone sheet drag", async ({
  target,
  discovery,
  signIn,
  openContext,
}) => {
  const org = await target.makeOrg(1);
  const signedIn = await signIn(org, personAt(org, 0));
  const context = await openContext(
    await signedIn.page.context().storageState(),
    {
      hasTouch: true,
      viewport: { width: 390, height: 667 },
    },
  );
  const page = await context.newPage();
  await page.goto(discovery.bases.web + settings);
  await page.getByRole("button", { name: /Two-step sign-in/u }).click();
  const setup = page.getByRole("dialog");
  await setup.getByRole("button", { name: "I've added it" }).click();
  await fillCode(setup, codeLabel, secondStepFixture.code);
  const receipt = page.getByRole("dialog", { name: "Save your backup codes" });
  await expect(receipt).toHaveAttribute("data-presentation", "sheet");
  await expect(receipt).not.toHaveAttribute("data-starting-style", "");
  const box = await receipt.boundingBox();
  if (!box) throw new Error("Expected the receipt sheet");
  const position = { x: box.x + box.width / 2, y: box.y + 8 };
  const touch = await context.newCDPSession(page);
  await touch.send("Input.dispatchTouchEvent", {
    type: "touchStart",
    touchPoints: [position],
  });
  for (const distance of [30, 70, 120, 180]) {
    await touch.send("Input.dispatchTouchEvent", {
      type: "touchMove",
      touchPoints: [{ ...position, y: position.y + distance }],
    });
  }
  await touch.send("Input.dispatchTouchEvent", {
    type: "touchEnd",
    touchPoints: [],
  });
  await expect(
    receipt.getByRole("list", { name: "10 backup codes" }),
  ).toBeVisible();
  await receipt.getByRole("button", { name: "I saved them" }).click();
  await expect(
    page.getByRole("button", { name: "Done", exact: true }),
  ).toBeVisible();
});

test("web/account/accounts: A failed authenticator launch leaves Scan open when a later tab switch returns", async ({
  target,
  discovery,
  signIn,
  openContext,
}) => {
  const org = await target.makeOrg(1);
  const signedIn = await signIn(org, personAt(org, 0));
  const context = await openContext(
    await signedIn.page.context().storageState(),
    {
      hasTouch: true,
      viewport: { width: 390, height: 667 },
    },
  );
  const page = await context.newPage();
  await page.clock.install();
  await page.addInitScript(() => {
    window.addEventListener("click", (event) => {
      if (
        event.target instanceof Element &&
        event.target.closest('a[href^="otpauth:"]')
      )
        event.preventDefault();
    });
  });
  await page.goto(discovery.bases.web + settings);
  await page.getByRole("button", { name: /Two-step sign-in/u }).click();
  const dialog = page.getByRole("dialog");
  const openApp = dialog.getByRole("link", { name: "Open my app" });
  async function returnFromApp() {
    await page.evaluate(() => {
      for (const hidden of [true, false]) {
        Object.defineProperty(document, "hidden", {
          configurable: true,
          value: hidden,
        });
        document.dispatchEvent(new Event("visibilitychange"));
      }
    });
  }
  await openApp.tap();
  await dialog.getByRole("button", { name: "Copy setup key" }).tap();
  await returnFromApp();
  await expect(
    dialog.getByRole("heading", { name: "Connect an authenticator app" }),
  ).toBeVisible();
  await openApp.tap();
  await page.clock.fastForward(2_000);
  await returnFromApp();
  await expect(dialog.getByLabel(codeLabel)).toBeFocused();
});
