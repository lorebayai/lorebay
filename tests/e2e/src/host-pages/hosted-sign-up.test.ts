import { expect, expectLinkNotice } from "../index";
import { test as base } from "./fixture";

const test = base.extend({ variant: "hosted" });
const email = "r&d@rowanfield.example";
const limited = "limited@rowanfield.example";
const botCheckScript = `
  window.turnstile = {
    render(node, { callback }) {
      node.textContent = "Fixture security check";
      callback("passed");
      return "widget";
    },
    remove() {},
    reset() {},
  };
  window.lorebayBotCheckReady();
`;

test("web/account/accounts: Sign up through the account store, send the link again and change the address", async ({
  page,
  discovery,
  hostRun,
}) => {
  const { calls } = hostRun.backend;
  const emailField = page.getByLabel("Email", { exact: true });
  const create = page.getByRole("button", { name: "Create account" });
  await page.goto(discovery.bases.web + "/sign-up");
  await expect(create).toBeVisible();
  await expect(page.getByLabel("Name", { exact: true })).toHaveCount(0);
  await expect(page.getByLabel("Password", { exact: true })).toHaveCount(0);
  await expect(page.getByText("Use at least 8 characters.")).toHaveCount(0);

  await emailField.fill(limited);
  await create.click();
  await expect(
    page.getByText("Nothing after a few minutes? Try Google or GitHub."),
  ).toBeVisible();
  expect(calls.at(-1)).toMatchObject({ call: "handOffSignUp" });
  expect((calls.at(-1) as { form: object }).form).toEqual({
    mode: "hosted",
    email: limited,
    next: expect.any(String) as unknown,
    languages: { languageDetected: "en" },
  });
  await page.getByRole("button", { name: "Send it again" }).click();
  await expect(
    page.getByText("Try again in 40 minutes.").first(),
  ).toBeVisible();

  await page.getByRole("button", { name: "Change it" }).click();
  await expect(emailField).toHaveValue(limited);
  await emailField.fill(email);
  await create.click();
  await expect(page.getByText(email)).toBeVisible();
  expect(calls.at(-1)).toMatchObject({ form: { replaces: "receipt-1" } });
  await page.getByRole("button", { name: "Send it again" }).click();
  await expect(page.getByText("Sent again").first()).toBeVisible();
  expect(calls.at(-1)).toMatchObject({
    call: "resendConfirmation",
    form: { from: "sign_up", email, signUp: "receipt-1" },
  });

  hostRun.backend.set({ recovery: false, oidc: false });
  await page.goto(discovery.bases.web + "/sign-up");
  await expectLinkNotice(page);
  await page.goto(discovery.bases.web + "/sign-in");
  await expect(create).toHaveCount(0);
  await expect(page.getByRole("link", { name: "Sign up" })).toHaveCount(0);

  await page.route("https://challenges.cloudflare.com/**", (route) =>
    route.fulfill({ contentType: "text/javascript", body: botCheckScript }),
  );
  hostRun.backend.set({ oidc: true, botCheck: true });
  await page.goto(discovery.bases.web + "/sign-up");
  await expect(page.getByText("Fixture security check")).toBeVisible();
  await page.getByRole("button", { name: "Continue with Google" }).click();
  await expect
    .poll(() => calls.at(-1))
    .toMatchObject({
      call: "signIn",
      form: { method: "oidc", provider: "google", botCheck: "passed" },
    });
});

const address = "elena+news@rowanfield.example";
const confirmAddress = (web: string, code: string, kind = "sign_up") =>
  `${web}/auth/confirm?${new URLSearchParams({ code, kind, email: address }).toString()}`;

test("web/account/accounts: Confirm a hosted sign-up with a name and password", async ({
  page,
  discovery,
  hostRun,
}) => {
  const { calls } = hostRun.backend;
  const nameField = page.getByLabel("Name", { exact: true });
  const passwordField = page.getByLabel("Password", { exact: true });
  const confirm = page.getByRole("button", { name: "Confirm" });
  await page.goto(confirmAddress(discovery.bases.web, "good"));
  await expect(page.getByText(address)).toBeVisible();
  await expect(page.getByText("Use at least 8 characters.")).toBeVisible();
  await expect(nameField).toBeVisible();
  await expect(page).not.toHaveURL(/code=|email=/);
  expect(calls).toHaveLength(0);

  await passwordField.fill("seven77");
  await confirm.click();
  await expect(nameField).toHaveAttribute("aria-invalid", "true");
  await expect(passwordField).toHaveAttribute("aria-invalid", "true");
  await expect(passwordField).toHaveAccessibleDescription(
    "Use at least 8 characters.",
  );
  await expect(
    page.locator("form").getByText("Use at least 8 characters."),
  ).toHaveCount(1);
  expect(calls).toHaveLength(0);

  await nameField.fill("Refused");
  await passwordField.fill("eight888");
  await confirm.click();
  await expect(page.getByText("Use another name.")).toBeVisible();
  await expect(nameField).toHaveValue("Refused");
  await expect(page).not.toHaveURL(/code=|email=/);

  await nameField.fill("Elena Ortiz");
  await passwordField.fill("eight888");
  await confirm.click();
  await expect(page).toHaveURL(/\/sign-in/);
  expect((calls.at(-1) as { form: object }).form).toEqual({
    step: "confirm_link",
    code: "good",
    kind: "sign_up",
    email: address,
    name: "Elena Ortiz",
    password: "eight888",
    languages: { languageDetected: "en" },
  });
});

test("web/account/accounts: Open a sign-up link that can't finish", async ({
  page,
  discovery,
  hostRun,
}) => {
  const web = discovery.bases.web;
  const finish = async (code: string) => {
    await page.goto(confirmAddress(web, code));
    await page.getByLabel("Name", { exact: true }).fill("Elena Ortiz");
    await page.getByLabel("Password", { exact: true }).fill("eight888");
    await page.getByRole("button", { name: "Confirm" }).click();
  };
  const title = page.getByRole("heading", { name: "Sign-up didn’t finish" });
  await page.goto(`${web}/auth/confirm?code=good&kind=sign_up`);
  await expect(page.getByText("This link is invalid")).toBeVisible();

  await finish("dead");
  await expect(
    page.getByText("If a newer email from us arrived, use its link."),
  ).toBeVisible();
  await expect(
    page.getByRole("link", { name: "Send a new link" }),
  ).toHaveAttribute("href", /\/sign-up$/);

  await finish("unsaved");
  await expect(title).toBeVisible();
  await expect(page.getByText("may not be saved")).toBeVisible();
  await expect(
    page.getByRole("link", { name: "Forgot password" }),
  ).toHaveAttribute("href", /\/forgot-password$/);
  await expect(page.getByText("confirmed")).toHaveCount(0);

  await finish("blocked");
  await expect(page.getByText("Ask your admin to let you in.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Confirm" })).toHaveCount(0);
  await expect(page.getByRole("link", { name: "Forgot password" })).toHaveCount(
    0,
  );

  await finish("throws");
  await expect(page.getByText("Try again in a minute.")).toBeVisible();
  await expect(page.getByLabel("Name", { exact: true })).toHaveValue(
    "Elena Ortiz",
  );

  hostRun.backend.set({ recovery: false });
  await finish("unsaved");
  await expect(title).toBeVisible();
  await expect(page.getByRole("link", { name: "Sign in" })).toBeVisible();

  hostRun.backend.set({ recovery: true });
  const kind = "email_change";
  await page.goto(confirmAddress(web, "good", kind));
  await expect(page.getByLabel("Name", { exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Confirm" }).click();
  await expect
    .poll(() => (hostRun.backend.calls.at(-1) as { form: object }).form)
    .toEqual({ step: "confirm_link", code: "good", kind });
  // Nothing stands between the title and the button where there is nothing to add.
  await expect(
    page
      .getByRole("heading", {
        name: "This link expired, or was used already",
      })
      .locator(
        "xpath=ancestor-or-self::*[following-sibling::*][1]/following-sibling::*[1]",
      ),
  ).toContainText("Continue");
  const signInProfile = `${web}/sign-in?next=${encodeURIComponent("/settings/profile")}`;
  await expect(page.getByRole("link", { name: "Send a new link" })).toHaveCount(
    0,
  );
  for (const [code, label] of [
    ["good", "Continue"],
    ["confirmed", "Sign in"],
    ["other", "Sign in"],
  ] as const) {
    await page.goto(confirmAddress(web, code, kind));
    await page.getByRole("button", { name: "Confirm" }).click();
    await expect(page.getByRole("link", { name: label })).toHaveAttribute(
      "href",
      signInProfile,
    );
  }
  hostRun.backend.set({ recoveryMode: "run" });
  await page.goto(confirmAddress(web, "joined", "recovery"));
  await page.getByRole("button", { name: "Confirm" }).click();
  await expect(page).toHaveURL(web + "/");
  for (const [code, label] of [
    ["good", "Continue"],
    ["confirmed", "Profile"],
    ["other", "Profile"],
  ] as const) {
    await page.goto(confirmAddress(web, code, kind));
    await page.getByRole("button", { name: "Confirm" }).click();
    await expect(page.getByRole("link", { name: label })).toHaveAttribute(
      "href",
      `${web}/settings/profile`,
    );
  }
});

test("web/account/accounts: Sign up again in a browser whose account was deleted", async ({
  page,
  discovery,
  hostRun,
}) => {
  const web = discovery.bases.web;
  // A recovery the server runs signs the browser in on Confirm.
  hostRun.backend.set({ recoveryMode: "run" });
  await page.goto(confirmAddress(web, "reset", "recovery"));
  await page.getByRole("button", { name: "Confirm" }).click();
  await expect(page).toHaveURL(/\/new-password/);

  hostRun.backend.set({ refusal: "caller.account_deleted" });
  await page.goto(web + "/sign-up");
  await page.getByLabel("Email", { exact: true }).fill(email);
  await page.getByRole("button", { name: "Create account" }).click();
  await expect(page.getByText(email)).toBeVisible();
  expect(hostRun.backend.calls.at(-1)).toMatchObject({ call: "handOffSignUp" });
});

test("web/account/accounts: Show an error where a gateway refuses the sign-in check", async ({
  page,
  discovery,
  hostRun,
}) => {
  const web = discovery.bases.web;
  // A recovery the server runs signs the browser in on Confirm.
  hostRun.backend.set({ recoveryMode: "run" });
  await page.goto(confirmAddress(web, "reset", "recovery"));
  await page.getByRole("button", { name: "Confirm" }).click();
  await expect(page).toHaveURL(/\/new-password/);

  hostRun.backend.set({ gatewayRefuses: true });
  await page.goto(web + "/sign-up");
  await expect(page.getByRole("link", { name: "Try again" })).toBeVisible();
  await expect(page).toHaveURL(web + "/sign-up");
});

test("web/account/accounts: Keep sign-up as it is where the server runs it", async ({
  page,
  discovery,
  hostRun,
}) => {
  const web = discovery.bases.web;
  const sent = () =>
    (hostRun.backend.calls.at(-1) as { form: object } | undefined)?.form;
  const plain = {
    step: "confirm_link",
    code: "good",
    kind: "sign_up",
    languages: { languageDetected: "en" },
  };
  hostRun.backend.set({ signUpMode: "run" });
  await page.goto(web + "/sign-up");
  for (const label of ["Name", "Email", "Password", "Username"])
    await expect(page.getByLabel(label, { exact: true })).toBeVisible();
  await expect(page.getByText("Use at least 12 characters.")).toBeVisible();

  await page.goto(confirmAddress(web, "good"));
  await expect(page.getByLabel("Name", { exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Confirm" }).click();
  await expect.poll(sent).toEqual(plain);

  hostRun.backend.set({ signUpMode: "hosted" });
  await page.goto(confirmAddress(web, "good"));
  await page.getByLabel("Name", { exact: true }).fill("Elena Ortiz");
  await page.getByLabel("Password", { exact: true }).fill("eight888");
  const before = hostRun.backend.calls.length;
  hostRun.backend.set({ signUpMode: "run" });
  await page.getByRole("button", { name: "Confirm" }).click();
  await expect.poll(() => hostRun.backend.calls.length).toBe(before + 1);
  expect(sent()).toEqual(plain);
});

test("web/account/accounts: Send the confirmation again from Sign in", async ({
  page,
  discovery,
  hostRun,
}) => {
  await page.goto(discovery.bases.web + "/sign-in");
  await page.getByLabel("Email", { exact: true }).fill(email);
  await page.getByLabel("Password", { exact: true }).fill("eight888");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await page.getByRole("button", { name: "Send it again" }).click();
  await expect(page.getByText("Sent again").first()).toBeVisible();
  expect(hostRun.backend.calls.at(-1)).toMatchObject({
    call: "resendConfirmation",
    form: { from: "sign_in", email },
    cookies: { "lorebay-fixture-proof": "proof" },
  });

  await page.goto(discovery.bases.web + "/sign-in");
  await page.getByLabel("Email", { exact: true }).fill(limited);
  await page.getByLabel("Password", { exact: true }).fill("eight888");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await page.getByRole("button", { name: "Send it again" }).click();
  await expect(
    page.getByText("Try again in 40 minutes.").first(),
  ).toBeVisible();
});
