import { expect } from "../index";
import { test as base } from "./fixture";

const test = base.extend({ variant: "hosted" });
const address = "elena@rowanfield.example";

test("web/account/accounts: Reset a forgotten password through the account store", async ({
  page,
  discovery,
  hostRun,
}) => {
  const { calls } = hostRun.backend;
  const web = discovery.bases.web;
  const first = page.getByLabel("New password", { exact: true });
  const second = page.getByLabel("Confirm new password", { exact: true });
  const save = async (password: string, repeated = password) => {
    await first.fill(password);
    await second.fill(repeated);
    await page.getByRole("button", { name: "Save password" }).click();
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
  await save("orchard-lantern");
  await expect(
    page.getByRole("heading", { name: "Your password is saved" }),
  ).toBeVisible();
  const changes = calls.filter(
    (call) => (call as { call: string }).call === "changePassword",
  ) as { body: unknown; key: string }[];
  expect(changes.map(({ body }) => body)).toEqual([
    { password: "used-already", recovery_reference: "reference-1" },
    { password: "orchard-lantern", recovery_reference: "reference-1" },
  ]);
  // An edited form goes with its own key.
  expect(changes[1]?.key).not.toBe(changes[0]?.key);
});
