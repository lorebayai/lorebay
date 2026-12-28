import type { Browser, Page } from "@playwright/test";

import { expect, Shell } from "../index";
import { test as base } from "./fixture";

const test = base.extend({ variant: "hosted" });
const address = "elena@rowanfield.example";
const person = "person@example.com";

function fieldText(page: Page, text: string) {
  return page.locator("form").getByText(text);
}

// Next's route announcer is an alert too, and can be empty.
function recoveryAlert(page: Page, text: string) {
  return page
    .locator('[role="alert"]:not(#__next-route-announcer__)')
    .getByText(text);
}

async function save(page: Page, password: string, repeated = password) {
  await page.getByLabel("New password", { exact: true }).fill(password);
  await page.getByLabel("Confirm new password", { exact: true }).fill(repeated);
  await page.getByRole("button", { name: "Save password" }).click();
}

function changes(calls: unknown[]) {
  return calls.filter(
    (call) => (call as { call: string }).call === "changePassword",
  ) as { body: unknown; key: string }[];
}

function bodies(passwords: string[]) {
  return passwords.map((password) => ({
    password,
    recovery_reference: "reference-1",
  }));
}

function linkUses(calls: unknown[]) {
  return calls.filter(
    (call) =>
      (call as { form?: { step: string } }).form?.step === "confirm_link",
  ).length;
}

async function signIns(page: Page) {
  const cookies = await page.context().cookies();
  return cookies.filter(({ name }) =>
    name.startsWith("__Host-lorebay-session"),
  );
}

async function held(page: Page) {
  const cookies = await page.context().cookies();
  return cookies.filter(({ name }) => name.startsWith("__Host-lorebay-held"));
}

async function signIn(page: Page, web: string, password: string) {
  await page.goto(web + "/sign-in");
  await page.getByLabel("Email", { exact: true }).fill(person);
  await page.getByLabel("Password", { exact: true }).fill(password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
}

/** Gives this browser a sign-in that passed no page which drops a held link. */
async function signInElsewhere(browser: Browser, page: Page, web: string) {
  const other = await browser.newContext();
  const elsewhere = await other.newPage();
  await signIn(elsewhere, web, "their-lantern");
  await expect.poll(() => signIns(elsewhere)).not.toEqual([]);
  await page.context().addCookies(await other.cookies());
  await other.close();
}

test("web/account/accounts: Reset a forgotten password through the account store", async ({
  page,
  discovery,
  hostRun,
}) => {
  const { calls } = hostRun.backend;
  const web = discovery.bases.web;
  await page.goto(web + "/forgot-password");
  await page.getByLabel("Email", { exact: true }).fill(address);
  await page.getByRole("button", { name: "Send the link" }).click();
  await expect(
    page.getByText("If an account uses that address, a link is on its way."),
  ).toBeVisible();
  expect(calls.at(-1)).toMatchObject({
    call: "recover",
    form: { step: "hosted_start", email: address },
  });

  const before = calls.length;
  // Left by a sign-in the server asked to be made again.
  const fresh = "__Host-lorebay-fresh";
  await page.context().addCookies([
    {
      name: fresh,
      value: "challenge",
      domain: new URL(web).hostname,
      path: "/",
      secure: true,
    },
  ]);
  await page.goto(`${web}/auth/confirm?code=reset&kind=recovery`);
  await expect(fieldText(page, "Use at least 8 characters.")).toBeVisible();
  // 40 characters, and 80 bytes.
  await save(page, "é".repeat(40));
  await expect(fieldText(page, "Use a shorter password.")).toBeVisible();
  await save(page, "orchard-lantern", "orchard-lanterns");
  await expect(fieldText(page, "Passwords don't match.")).toBeVisible();
  expect(calls).toHaveLength(before);

  await save(page, "used-already");
  await expect(
    fieldText(page, "Choose a password you don't use here already."),
  ).toBeVisible();
  await expect(page.getByLabel("New password", { exact: true })).toHaveValue(
    "",
  );
  expect(await signIns(page)).toEqual([]);

  await save(page, "answer-lost");
  await expect(
    recoveryAlert(page, "We don't know yet whether your password was saved."),
  ).toBeVisible();
  expect(await signIns(page)).toEqual([]);

  await page.getByRole("button", { name: "Save password" }).click();
  await expect(
    page.getByRole("heading", { name: "Your password is saved" }),
  ).toBeVisible();
  await expect(
    page.getByText(
      "Your other devices are signed out. Your connected tools still work.",
    ),
  ).toBeVisible();
  expect(await signIns(page)).not.toEqual([]);
  expect(await held(page)).toEqual([]);
  const left = await page.context().cookies();
  expect(left.map(({ name }) => name)).not.toContain(fresh);
  expect(linkUses(calls)).toBe(1);
  const sent = changes(calls);
  expect(sent.map(({ body }) => body)).toEqual(
    bodies(["used-already", "answer-lost", "answer-lost"]),
  );
  expect(new Set(sent.map(({ key }) => key)).size).toBe(2);
});

test("web/account/accounts: Finish a reset on the new password page after a second step", async ({
  browser,
  page,
  discovery,
  hostRun,
}) => {
  const { calls } = hostRun.backend;
  const web = discovery.bases.web;
  await page.goto(`${web}/auth/confirm?code=reset&kind=recovery`);
  await save(page, "held-at-second-step");
  await expect(page).toHaveURL(
    web + "/sign-in/second-step?next=%2Fforgot-password%2Fnew-password",
  );
  await page.goto(web + "/forgot-password/new-password");

  // Without scripts, a second press takes a new key, so it cannot report another save.
  const bare = await browser.newContext({
    javaScriptEnabled: false,
    storageState: await page.context().storageState(),
  });
  const plain = await bare.newPage();
  await plain.goto(web + "/forgot-password/new-password");
  await save(plain, "answer-lost");
  await expect(
    recoveryAlert(plain, "We don't know yet whether your password was saved."),
  ).toBeVisible();
  await save(plain, "answer-lost");
  await expect(
    plain.getByText("This link expired, or was used already"),
  ).toBeVisible();
  await bare.close();

  await save(page, "orchard-lantern");
  await expect(
    page.getByRole("heading", { name: "Your password is saved" }),
  ).toBeVisible();
  const sent = changes(calls);
  expect(sent.map(({ body }) => body)).toEqual(
    bodies([
      "held-at-second-step",
      "answer-lost",
      "answer-lost",
      "orchard-lantern",
    ]),
  );
  expect(new Set(sent.map(({ key }) => key)).size).toBe(4);
  expect(await held(page)).toEqual([]);
});

test("web/account/accounts: Forget a held reset link on sign-out", async ({
  browser,
  page,
  discovery,
}) => {
  const web = discovery.bases.web;
  await page.goto(`${web}/auth/confirm?code=reset&kind=recovery`);
  await save(page, "used-already");
  await expect(
    fieldText(page, "Choose a password you don't use here already."),
  ).toBeVisible();
  expect(await held(page)).not.toEqual([]);

  await signInElsewhere(browser, page, web);
  await page.goto(web + "/help");
  await new Shell(page, web).signOut();
  expect(await held(page)).toEqual([]);
});

test("web/account/accounts: Keep the outcome unknown when a password retry loses its recovery proof", async ({
  page,
  discovery,
  hostRun,
}) => {
  const web = discovery.bases.web;
  await page.goto(`${web}/auth/confirm?code=reset&kind=recovery`);
  await save(page, "held-at-second-step");
  await expect(page).toHaveURL(
    web + "/sign-in/second-step?next=%2Fforgot-password%2Fnew-password",
  );
  await page.goto(web + "/forgot-password/new-password");
  await save(page, "answer-lost");
  await expect(
    recoveryAlert(page, "We don't know yet whether your password was saved."),
  ).toBeVisible();

  const name = "__Host-lorebay-recovery";
  await expect
    .poll(async () =>
      (await page.context().cookies()).some((c) => c.name === name),
    )
    .toBe(true);
  await page.context().clearCookies({ name });
  await page.getByRole("button", { name: "Save password" }).click();
  await expect(
    page.getByText("This link expired, or was used already"),
  ).toBeVisible();
  await expect(
    page.getByText(/We don’t know whether your password was saved/u),
  ).toBeVisible();
  expect(changes(hostRun.backend.calls)).toHaveLength(2);
});

test("web/account/accounts: Keep an uncertain save across a temporary refusal to reopen the recovery link", async ({
  page,
  discovery,
  hostRun,
}) => {
  await page.goto(
    `${discovery.bases.web}/auth/confirm?code=reset&kind=recovery`,
  );
  await save(page, "answer-lost");
  const unknown = recoveryAlert(
    page,
    "We don't know yet whether your password was saved.",
  );
  await expect(unknown).toBeVisible();
  expect(await held(page)).not.toEqual([]);
  await page.context().clearCookies({ name: /^__Host-lorebay-held/u });

  const submit = page.getByRole("button", { name: "Save password" });
  hostRun.backend.set({ recoveryRefusal: "unavailable" });
  await submit.click();
  await expect.poll(() => linkUses(hostRun.backend.calls)).toBe(2);
  await expect(unknown).toBeVisible();
  await expect(submit).toBeEnabled();

  hostRun.backend.set({ recoveryRefusal: "used" });
  await submit.click();
  await expect(
    page.getByText("This link expired, or was used already"),
  ).toBeVisible();
  await expect(
    page.getByText(/We don’t know whether your password was saved/u),
  ).toBeVisible();
  expect(changes(hostRun.backend.calls)).toHaveLength(1);
});

test("web/account/accounts: Carry a refused recovery password save to sign-in", async ({
  page,
  discovery,
  hostRun,
}) => {
  const web = discovery.bases.web;
  await page.goto(`${web}/auth/confirm?code=reset&kind=recovery`);
  await save(page, "held-at-second-step");
  await expect(page).toHaveURL(
    web + "/sign-in/second-step?next=%2Fforgot-password%2Fnew-password",
  );
  await page.goto(web + "/forgot-password/new-password");
  // Keep the watched tab in place until the password action receives the refusal.
  await page.route("**/web/counts?**", (route) =>
    route.fulfill({ status: 204 }),
  );
  hostRun.backend.set({ refusal: "session.ended" });
  await save(page, "orchard-lantern");
  await expect(page).toHaveURL(/\/sign-in\?.*notice=password\.not_saved/u);
  await expect(
    page.getByText("Your sign-in ended. Your password wasn’t saved.", {
      exact: true,
    }),
  ).toBeVisible();
  expect(changes(hostRun.backend.calls)).toHaveLength(1);
});

test("web/account/accounts: End another sign-in before a reset link's next press", async ({
  browser,
  page,
  discovery,
  hostRun,
}) => {
  const web = discovery.bases.web;
  await page.goto(`${web}/auth/confirm?code=reset&kind=recovery`);
  await save(page, "used-already");
  await expect(
    fieldText(page, "Choose a password you don't use here already."),
  ).toBeVisible();

  await signInElsewhere(browser, page, web);
  await save(page, "orchard-lantern");
  await expect(
    page.getByRole("heading", { name: "Your password is saved" }),
  ).toBeVisible();
  expect(hostRun.backend.counts.signOut).toBe(1);
});

test("web/account/accounts: Say a used reset link may have a newer one", async ({
  page,
  discovery,
}) => {
  await page.goto(
    `${discovery.bases.web}/auth/confirm?code=dead&kind=recovery`,
  );
  await save(page, "orchard-lantern");
  await expect(
    page.getByText("This link expired, or was used already"),
  ).toBeVisible();
  await expect(
    page.getByText("If a newer email from us arrived, use its link."),
  ).toBeVisible();
});

test("web/account/accounts: Reset a password before choosing a username", async ({
  page,
  discovery,
  hostRun,
}) => {
  const web = discovery.bases.web;
  const username = page.getByRole("heading", { name: "Choose your username" });
  hostRun.backend.set({ usernameConfirmed: false });
  await page.goto(
    `${web}/auth/confirm?code=joined&kind=sign_up&email=${encodeURIComponent(person)}`,
  );
  await page.getByLabel("Name", { exact: true }).fill("Elena Ortiz");
  await page.getByLabel("Password", { exact: true }).fill("first-lantern");
  await page.getByRole("button", { name: "Confirm" }).click();
  await expect(username).toBeVisible();
  await page.context().clearCookies();

  await page.goto(`${web}/auth/confirm?code=reset&kind=recovery`);
  await save(page, "orchard-lantern");
  await page.getByRole("link", { name: "Continue" }).click();
  await expect(username).toBeVisible();
  await page.context().clearCookies();

  await signIn(page, web, "first-lantern");
  await expect(
    page.getByText("That email and password don't match."),
  ).toBeVisible();
  await signIn(page, web, "orchard-lantern");
  await expect(username).toBeVisible();
});

test("web/account/accounts: Set a new password before choosing a username", async ({
  page,
  discovery,
  hostRun,
}) => {
  // A recovery the server runs confirms the link first, then asks for the password.
  hostRun.backend.set({ usernameConfirmed: false, recoveryMode: "run" });
  await page.goto(
    `${discovery.bases.web}/auth/confirm?code=reset&kind=recovery`,
  );
  await page.getByRole("button", { name: "Confirm" }).click();
  await save(page, "orchard-lantern");
  await page.getByRole("link", { name: "Continue" }).click();
  await expect(
    page.getByRole("heading", { name: "Choose your username" }),
  ).toBeVisible();
});
