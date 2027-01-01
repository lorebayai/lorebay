import type { Locator, Page } from "@playwright/test";

import { expect, isSignInFor, personAt } from "../index";
import { test as base } from "./fixture";
import { secondStepFixture } from "./second-step-backend";

const test = base.extend({ variant: "second-step" });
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
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  await page.goto(discovery.bases.web + settings);
  const dialog = page.getByRole("dialog").or(page.getByRole("alertdialog"));
  const codes = dialog.getByRole("list", { name: "10 backup codes" });
  const codeLabel = "Code from your authenticator app";

  await page.getByRole("button", { name: "Set up" }).click();
  await fillCode(dialog, codeLabel, "000000");
  await dialog.getByRole("button", { name: "Turn on and view codes" }).click();
  await expect(dialog.getByText(secondStepFixture.refusal)).toBeVisible();
  await fillCode(dialog, codeLabel, secondStepFixture.code);
  await dialog.getByRole("button", { name: "Turn on and view codes" }).click();
  await expect(codes).toContainText(secondStepFixture.codes[0] ?? "");
  await dialog.getByRole("button", { name: "I saved them" }).click();
  await expect(page.getByText("On since Nov 19")).toBeVisible();
  await expect(page.getByText(secondStepFixture.codes[0] ?? "")).toHaveCount(0);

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
  await page.getByRole("button", { name: "Continue" }).click();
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
  await page.getByRole("button", { name: "Set up authenticator" }).click();
  await fillCode(
    page,
    "Code from your authenticator app",
    secondStepFixture.code,
  );
  await page.getByRole("button", { name: "Set up authenticator" }).click();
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
  await page.getByRole("button", { name: "Set up authenticator" }).click();
  await expect(
    page.getByLabel("Code from your authenticator app"),
  ).toBeVisible();

  await page.goto(discovery.bases.web + "/help");
  await page.goto(secondStepAddress(discovery.bases.web));
  await expect(
    page.getByRole("button", { name: "Set up authenticator" }),
  ).toBeVisible();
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
  await fillCode(page, "Authenticator code", secondStepFixture.code);
  hostRun.backend.set({ refusal: "auth.unauthorized" });
  await page.getByRole("button", { name: "Continue" }).click();
  await page.waitForURL((url) => isSignInFor(url, web, step));
});

const lockedRetryPattern =
  /Too many tries\. Try again at .*\d{1,2}:\d{2}.* UTC/u;

test("web/account/accounts: Show lock retry time and fallback in settings dialogs", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  const dialog = page.getByRole("dialog").or(page.getByRole("alertdialog"));
  const codeLabel = "Code from your authenticator app";
  await page.goto(discovery.bases.web + settings);

  await page.getByRole("button", { name: "Set up" }).click();
  await fillCode(dialog, codeLabel, "000000");
  hostRun.backend.set({
    secondStepLock: {
      retryAt: new Date(Date.now() + 10 * 60_000).toISOString(),
    },
  });
  await dialog.getByRole("button", { name: "Turn on and view codes" }).click();
  await expect(dialog.getByText(lockedRetryPattern)).toBeVisible();
  await expect(
    dialog.getByRole("button", { name: "Turn on and view codes" }),
  ).toBeDisabled();

  hostRun.backend.set({ secondStep: "on", secondStepLock: {} });
  await page.goto(discovery.bases.web + settings);
  await page.getByRole("button", { name: "New codes" }).click();
  await fillCode(dialog, codeLabel, "000000");
  await dialog.getByRole("button", { name: "Make new backup codes" }).click();
  await expect(dialog.getByText(secondStepFixture.lockedRefusal)).toBeVisible();
  await expect(
    dialog.getByRole("button", { name: "Make new backup codes" }),
  ).toBeDisabled();
});

test("web/account/accounts: Show refusal kind and lock retry time after a backup code", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  const codeLabel = "Code from your authenticator app";
  const retryAt = new Date(Date.now() + 10 * 60_000).toISOString();
  hostRun.backend.set({ secondStep: "on" });
  await page.goto(secondStepAddress(discovery.bases.web));
  await useBackupCode(page);

  hostRun.backend.set({ secondStepLock: { retryAt } });
  await page.getByRole("button", { name: "Set up authenticator" }).click();
  await expect(page.getByText(lockedRetryPattern)).toHaveCount(1);

  hostRun.backend.set({ secondStepLock: undefined });
  await page.getByRole("button", { name: "Set up authenticator" }).click();
  await fillCode(page, codeLabel, "000000");
  await page.getByRole("button", { name: "Set up authenticator" }).click();
  await expect(page.getByText(secondStepFixture.refusal)).toHaveCount(1);
  await expect(page.getByLabel(codeLabel, { exact: true })).toHaveAttribute(
    "aria-invalid",
    "true",
  );
  await expect(page.getByRole("main").getByRole("alert")).toHaveCount(0);

  hostRun.backend.set({ secondStepLock: { retryAt } });
  await page.getByRole("button", { name: "Set up authenticator" }).click();
  await expect(page.getByText(lockedRetryPattern)).toHaveCount(1);
  await expect(
    page.getByRole("button", { name: "Set up authenticator" }),
  ).toBeDisabled();
});
