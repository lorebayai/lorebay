import { expect } from "../index";
import { test as base } from "./fixture";

const test = base.extend({ variant: "hosted" });
const address = "elena@rowanfield.example";

test("web/account/accounts: Reset a forgotten password through the account store", async ({
  browser,
  page,
  discovery,
  hostRun,
}) => {
  const { calls } = hostRun.backend;
  const web = discovery.bases.web;
  const save = async (password: string, repeated = password, on = page) => {
    await on.getByLabel("New password", { exact: true }).fill(password);
    await on.getByLabel("Confirm new password", { exact: true }).fill(repeated);
    await on.getByRole("button", { name: "Save password" }).click();
  };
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

  await page.goto(`${web}/auth/confirm?code=reset&kind=recovery`);
  await page.getByRole("button", { name: "Confirm" }).click();
  await expect(page.getByText("Use at least 8 characters.")).toBeVisible();
  const before = calls.length;
  // 40 characters, and 80 bytes.
  await save("é".repeat(40));
  await expect(page.getByText("Use a shorter password.")).toBeVisible();
  await save("orchard-lantern", "orchard-lanterns");
  await expect(page.getByText("Passwords don't match.")).toBeVisible();
  expect(calls).toHaveLength(before);

  await save("used-already");
  await expect(
    page.getByText("Choose a password you don't use here already."),
  ).toBeVisible();

  await save("held-at-second-step");
  await expect(page).toHaveURL(
    web + "/sign-in/second-step?next=%2Fforgot-password%2Fnew-password",
  );
  await page.goto(web + "/forgot-password/new-password");

  // Without scripts, only the answer's own state can carry the key to the next press.
  const bare = await browser.newContext({
    javaScriptEnabled: false,
    storageState: await page.context().storageState(),
  });
  const plain = await bare.newPage();
  await plain.goto(web + "/forgot-password/new-password");
  await save("answer-lost", "answer-lost", plain);
  await expect(
    plain.getByText("We don't know yet whether your password was saved."),
  ).toBeVisible();
  await save("answer-lost", "answer-lost", plain);
  await expect(
    plain.getByRole("heading", { name: "Your password is saved" }),
  ).toBeVisible();
  await bare.close();

  await save("orchard-lantern");
  await expect(
    page.getByRole("heading", { name: "Your password is saved" }),
  ).toBeVisible();
  const changes = calls.filter(
    (call) => (call as { call: string }).call === "changePassword",
  ) as { body: unknown; key: string }[];
  expect(changes.map(({ body }) => body)).toEqual(
    [
      "used-already",
      "held-at-second-step",
      "answer-lost",
      "answer-lost",
      "orchard-lantern",
    ].map((password) => ({ password, recovery_reference: "reference-1" })),
  );
  // Only the press after an unsure answer repeats a key.
  expect(changes[3]?.key).toBe(changes[2]?.key);
  expect(new Set(changes.map(({ key }) => key)).size).toBe(4);
});
