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
  await expect(page.getByText(`For ${address}.`)).toBeVisible();
  await expect(fieldText(page, "Use at least 8 characters.")).toBeVisible();
  const describedBy = await page
    .getByLabel("New password", { exact: true })
    .getAttribute("aria-describedby");
  const descriptionTexts = await Promise.all(
    (describedBy ?? "")
      .split(/\s+/u)
      .filter(Boolean)
      .map((id) => page.locator(`[id="${id}"]`).textContent()),
  );
  expect(descriptionTexts.join(" ")).toContain(`For ${address}.`);
  expect(descriptionTexts.join(" ")).toContain("Use at least 8 characters.");
  // Revisit the link because useStripCode removes code from the address bar on mount.
  await page.goto(`${web}/auth/confirm?code=reset&kind=recovery`);
  await expect(page.getByText(`For ${address}.`)).toBeVisible();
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
  await expect(page.getByText(`For ${address}.`)).toBeVisible();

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
  await expect(plain.getByText("This link has ended")).toBeVisible();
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

test("web/account/accounts: Keep the outcome unknown when a changed password meets a used link", async ({
  page,
  discovery,
  hostRun,
}) => {
  await page.goto(
    `${discovery.bases.web}/auth/confirm?code=reset&kind=recovery`,
  );
  await save(page, "answer-lost");
  await expect(
    recoveryAlert(page, "We don't know yet whether your password was saved."),
  ).toBeVisible();
  await page.context().clearCookies({ name: /^__Host-lorebay-held/u });
  hostRun.backend.set({ linkUsed: true });
  await save(page, "orchard-lantern");
  await expect(
    page.getByText("We don’t know whether your password was saved."),
  ).toBeVisible();
});

test("web/account/accounts: Carry a refused recovery password save to sign-in", async ({
  page,
  discovery,
}) => {
  const web = discovery.bases.web;
  await page.goto(`${web}/auth/confirm?code=reset&kind=recovery`);
  await save(page, "held-at-second-step");
  await expect(page).toHaveURL(
    web + "/sign-in/second-step?next=%2Fforgot-password%2Fnew-password",
  );
  await page.goto(web + "/forgot-password/new-password");
  await save(page, "ended-at-save");
  await expect(
    page.getByText("Your sign-in ended. Your password wasn’t saved."),
  ).toBeVisible();
  expect(await signIns(page)).toEqual([]);
});

test("web/account/accounts: Take a signed-in visitor past a password notice", async ({
  page,
  discovery,
}) => {
  const web = discovery.bases.web;
  await signIn(page, web, "their-lantern");
  await expect.poll(() => signIns(page)).not.toEqual([]);
  await page.goto(web + "/sign-in?notice=password.not_saved");
  await expect(page).not.toHaveURL(/\/sign-in/u);
});

test("web/account/accounts: Carry an unknown save outcome to sign-in", async ({
  page,
  discovery,
  hostRun,
}) => {
  const web = discovery.bases.web;
  await page.goto(`${web}/auth/confirm?code=reset&kind=recovery`);
  await save(page, "held-at-second-step");
  await expect(page).toHaveURL(/second-step/u);
  await page.goto(web + "/forgot-password/new-password");
  await save(page, "answer-lost");
  await expect(
    recoveryAlert(page, "We don't know yet whether your password was saved."),
  ).toBeVisible();
  hostRun.backend.set({ refusal: "session.ended" });
  await save(page, "orchard-lantern");
  await expect(
    page.getByText(
      "Your sign-in ended. We don’t know whether your password was saved.",
    ),
  ).toBeVisible();
});

test("web/account/accounts: Save no other account's password from an open reset page", async ({
  page,
  discovery,
  hostRun,
}) => {
  const web = discovery.bases.web;
  await page.goto(`${web}/auth/confirm?code=reset&kind=recovery`);
  await save(page, "held-at-second-step");
  await expect(page).toHaveURL(/second-step/u);
  await page.goto(web + "/forgot-password/new-password");

  const tab = await page.context().newPage();
  await tab.goto(`${web}/auth/confirm?code=reset-other&kind=recovery`);
  await save(tab, "held-at-second-step");
  await expect(tab).toHaveURL(/second-step/u);
  const sent = changes(hostRun.backend.calls).length;

  await save(page, "orchard-lantern");
  await expect(
    page.getByText("Your password wasn’t saved.", { exact: false }),
  ).toBeVisible();
  expect(changes(hostRun.backend.calls)).toHaveLength(sent);
  expect(await signIns(page)).not.toEqual([]);
});

test("web/account/accounts: Say a reset page without its proof has ended", async ({
  page,
  discovery,
}) => {
  const web = discovery.bases.web;
  await signIn(page, web, "their-lantern");
  await expect.poll(() => signIns(page)).not.toEqual([]);
  await page.goto(web + "/forgot-password/new-password");
  await expect(
    page.getByRole("heading", { name: "This link has ended" }),
  ).toBeVisible();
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
  await expect(
    page.getByRole("heading", { name: "This link has ended" }),
  ).toBeVisible();
  await expect(
    page.getByText("If a newer email from us arrived, use its link."),
  ).toBeVisible();
  await expect(
    page.getByRole("link", { name: "Back to sign in" }),
  ).toBeVisible();
  expect(new URL(page.url()).searchParams.has("code")).toBe(false);
});

test("web/account/accounts: Say a link ended on save when its state is unknown", async ({
  page,
  discovery,
}) => {
  await page.goto(
    `${discovery.bases.web}/auth/confirm?code=dead-on-save&kind=recovery`,
  );
  await expect(page.getByText(/^For\s+\S+@/u)).toHaveCount(0);
  await save(page, "orchard-lantern");
  await expect(page.getByText("This link has ended")).toBeVisible();
  await expect(page.getByText("Your password wasn’t saved.")).toBeVisible();
});

test("web/account/accounts: Warn when a reset link switches accounts and refuse a mismatch", async ({
  page,
  discovery,
  hostRun,
}) => {
  const web = discovery.bases.web;
  await signIn(page, web, "their-lantern");
  await expect.poll(() => signIns(page)).not.toEqual([]);
  const before = (await signIns(page)).map(({ value }) => value);

  await page.goto(`${web}/auth/confirm?code=reset-other&kind=recovery`);
  await expect(page.getByText("For jordan@rowanfield.example.")).toBeVisible();
  await expect(
    page.getByText("Saving switches this browser to this account."),
  ).toBeVisible();

  const sent = changes(hostRun.backend.calls).length;
  await page.goto(`${web}/auth/confirm?code=mismatch&kind=recovery`);
  await expect(page.getByText(`For ${address}.`)).toBeVisible();
  await save(page, "orchard-lantern");
  await expect(page.getByText("This link has ended")).toBeVisible();
  await expect(page.getByText("Your password wasn’t saved.")).toBeVisible();
  expect(changes(hostRun.backend.calls)).toHaveLength(sent);
  expect((await signIns(page)).map(({ value }) => value)).toEqual(before);
});

test("web/account/accounts: Leave a reset page unchanged when the link state is not known", async ({
  page,
  discovery,
}) => {
  await page.goto(
    `${discovery.bases.web}/auth/confirm?code=not-known&kind=recovery`,
  );
  await expect(
    page.getByRole("heading", { name: "Set a new password" }),
  ).toBeVisible();
  await expect(page.getByText(/^For\s+\S+@/u)).toHaveCount(0);
  await save(page, "orchard-lantern");
  await expect(
    page.getByRole("heading", { name: "Your password is saved" }),
  ).toBeVisible();
});

test("web/account/accounts: Wrap a long recovery address on a phone", async ({
  page,
  discovery,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(
    `${discovery.bases.web}/auth/confirm?code=reset-long&kind=recovery`,
  );
  await expect(
    page.getByText(
      "For aleksandra.wisniewska-kowalczyk.engineering-operations@rowanfield-international.example.",
    ),
  ).toBeVisible();
  const overflow = await page.evaluate(
    () =>
      document.documentElement.scrollWidth >
      document.documentElement.clientWidth,
  );
  expect(overflow).toBe(false);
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
  await expect(page.getByText(`For ${address}.`)).toBeVisible();
  await page.getByRole("button", { name: "Confirm" }).click();
  await save(page, "orchard-lantern");
  await page.getByRole("link", { name: "Continue" }).click();
  await expect(
    page.getByRole("heading", { name: "Choose your username" }),
  ).toBeVisible();
});
