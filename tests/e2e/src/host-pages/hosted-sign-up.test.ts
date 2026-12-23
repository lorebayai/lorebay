import { expect } from "../index";
import { test as base } from "./fixture";

const test = base.extend({ variant: "hosted" });
const email = "elena@rowanfield.example";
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
  const nameField = page.getByLabel("Name", { exact: true });
  const emailField = page.getByLabel("Email", { exact: true });
  const passwordField = page.getByLabel("Password", { exact: true });
  const create = page.getByRole("button", { name: "Create account" });
  await page.goto(discovery.bases.web + "/sign-up");
  await expect(page.getByText("Use at least 8 characters.")).toBeVisible();
  await expect(create).toBeVisible();
  await nameField.fill("Elena Ortiz");
  await emailField.fill("taken@rowanfield.example");
  await passwordField.fill("seven77");
  await create.click();
  await expect(passwordField).toHaveAttribute("aria-invalid", "true");
  expect(calls).toHaveLength(0);

  await passwordField.fill("eight888");
  await create.click();
  await expect(page.getByText("Use another email address.")).toBeVisible();
  await expect(nameField).toHaveValue("Elena Ortiz");
  await expect(emailField).toHaveValue("taken@rowanfield.example");

  await emailField.fill(email);
  await create.click();
  await expect(page.getByText(email)).toBeVisible();
  expect(calls.at(-1)).toMatchObject({
    call: "handOffSignUp",
    form: {
      mode: "hosted",
      name: "Elena Ortiz",
      email,
      password: "eight888",
      timeZone: await page.evaluate(
        () => Intl.DateTimeFormat().resolvedOptions().timeZone,
      ),
    },
  });

  await page.getByRole("button", { name: "Send it again" }).click();
  await expect(page.getByText("Sent again").first()).toBeVisible();
  expect(calls.at(-1)).toMatchObject({
    call: "resendConfirmation",
    form: { from: "sign_up", email, signUp: "receipt-1" },
  });

  await page.getByRole("button", { name: "Change it" }).click();
  await expect(nameField).toHaveValue("Elena Ortiz");
  await expect(emailField).toHaveValue(email);
  await expect(passwordField).toHaveValue("");
  await passwordField.fill("eight888");
  await create.click();
  await expect(page.getByText(email)).toBeVisible();
  expect(calls.at(-1)).toMatchObject({ form: { replaces: "receipt-1" } });

  hostRun.backend.set({ recovery: false });
  await page.goto(discovery.bases.web + "/sign-up");
  await expect(
    page.getByText("This server's web doesn't show this page."),
  ).toBeVisible();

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

test("web/account/accounts: Send the confirmation again from Sign in", async ({
  page,
  discovery,
  hostRun,
}) => {
  await page.goto(discovery.bases.web + "/sign-in");
  await page.getByLabel("Username or email", { exact: true }).fill(email);
  await page.getByLabel("Password", { exact: true }).fill("eight888");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await page.getByRole("button", { name: "Send it again" }).click();
  await expect(page.getByText("Sent again").first()).toBeVisible();
  expect(hostRun.backend.calls.at(-1)).toMatchObject({
    call: "resendConfirmation",
    form: { from: "sign_in", email },
    cookies: { "lorebay-fixture-proof": "proof" },
  });
});
