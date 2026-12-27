import type { Page } from "@playwright/test";
import { expect } from "../index";
import { test as base } from "./fixture";

const test = base.extend({ variant: "hosted" });
// The check answers only when the test calls its callback.
const botCheckScript = `
  window.turnstile = {
    render(node, options) {
      node.textContent = "Fixture security check";
      window.fixtureCheck = options;
      return "widget";
    },
    remove() { delete window.fixtureCheck; },
    reset() {},
  };
  window.lorebayBotCheckReady();
`;

async function answerCheck(page: Page, token: string) {
  await page.waitForFunction(() => "fixtureCheck" in window);
  await page.evaluate((value) => {
    const { fixtureCheck } = window as unknown as {
      fixtureCheck: { callback: (token: string) => void };
    };
    fixtureCheck.callback(value);
  }, token);
}

async function openSignIn(page: Page, web: string) {
  await page.route("https://challenges.cloudflare.com/**", (route) =>
    route.fulfill({ contentType: "text/javascript", body: botCheckScript }),
  );
  await page.goto(web + "/sign-in");
  await page
    .getByLabel("Email", { exact: true })
    .fill("elena@rowanfield.example");
  await page.getByLabel("Password", { exact: true }).fill("eight888");
}

test("web/account/accounts: Sign in while the security check still runs", async ({
  page,
  discovery,
  hostRun,
}) => {
  const { calls } = hostRun.backend;
  hostRun.backend.set({ botCheck: true });
  await openSignIn(page, discovery.bases.web);
  await page.waitForFunction(() => "fixtureCheck" in window);
  expect(
    await page.evaluate(
      () =>
        (window as unknown as { fixtureCheck: { language?: string } })
          .fixtureCheck.language,
    ),
  ).toBe("en");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page.getByRole("button", { name: "Checking…" })).toBeVisible();
  expect(calls).toHaveLength(0);
  await answerCheck(page, "passed");
  await expect(page.getByText("Confirm your email first.")).toBeVisible();
  expect(calls).toMatchObject([
    { call: "signIn", form: { botCheck: "passed" } },
  ]);
});

test("web/account/accounts: Try the security check again after Sign in refuses it", async ({
  page,
  discovery,
  hostRun,
}) => {
  const { calls } = hostRun.backend;
  const signIn = page.getByRole("button", { name: "Sign in", exact: true });
  hostRun.backend.set({ botCheck: true });
  await openSignIn(page, discovery.bases.web);
  await answerCheck(page, "refused");
  await signIn.click();
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByRole("button", { name: "Checking…" })).toBeVisible();
  await answerCheck(page, "renewed");
  await expect(
    page.getByText("Security check ready. Your details are kept."),
  ).toBeVisible();
  await signIn.click();
  await expect(page.getByText("Confirm your email first.")).toBeVisible();
  expect(calls.at(-1)).toMatchObject({
    call: "signIn",
    form: { botCheck: "renewed" },
  });
});

test("web/account/accounts: Keep a pending sign-in when the language changes", async ({
  page,
  discovery,
  hostRun,
}) => {
  const { calls } = hostRun.backend;
  hostRun.backend.set({ botCheck: true });
  await openSignIn(page, discovery.bases.web);
  await page.waitForFunction(() => "fixtureCheck" in window);
  await page.evaluate(() => {
    const win = window as unknown as {
      fixtureCheck: { callback: (token: string) => void };
      firstCallback: (token: string) => void;
    };
    win.firstCallback = win.fixtureCheck.callback;
  });
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page.getByRole("button", { name: "Checking…" })).toBeVisible();
  await page
    .getByRole("combobox", { name: "Language", exact: true })
    .selectOption("qaa");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.locator("html")).toHaveAttribute("lang", "qaa");
  await page.waitForFunction(() => "fixtureCheck" in window);
  await page.evaluate(() => {
    const win = window as unknown as {
      firstCallback: (token: string) => void;
    };
    win.firstCallback("stale");
  });
  expect(calls).toHaveLength(0);
  await answerCheck(page, "renewed");
  await expect(page.getByText("Confirm your email first.")).toBeVisible();
  expect(calls).toMatchObject([
    { call: "signIn", form: { botCheck: "renewed" } },
  ]);
});
