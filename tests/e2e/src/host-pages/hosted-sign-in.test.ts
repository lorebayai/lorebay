import { expect, personAt } from "../index";
import { test as base } from "./fixture";

const test = base.extend({ variant: "hosted" });

test("web/account/accounts: Take an email alone at sign-in through the account store", async ({
  page,
  discovery,
}) => {
  await page.goto(discovery.bases.web + "/sign-in");
  await expect(page.getByLabel("Email", { exact: true })).toHaveAttribute(
    "type",
    "email",
  );
});

base(
  "web/account/accounts: Keep the name and empty the password a sign-in refused",
  async ({ page, discovery }) => {
    await page.goto(discovery.bases.web + "/sign-in");
    const login = page.getByLabel("Username or email", { exact: true });
    const password = page.getByLabel("Password", { exact: true });
    const unknown = "nobody@example.com";
    await login.fill(unknown);
    await password.fill("wrong-lantern");
    await page.getByRole("button", { name: "Sign in", exact: true }).click();
    await expect(
      page.getByText("That email and password don't match."),
    ).toBeVisible();
    await expect(password).toHaveValue("");
    await expect(login).toHaveValue(unknown);
  },
);

for (const [title, path, target] of [
  [
    "web/account/accounts: Say a browser's sign-in ended when it can't be renewed",
    "/settings/profile",
    "/sign-in?next=%2Fsettings%2Fprofile&notice=session.ended",
  ],
  [
    "web/account/accounts: Say a browser's sign-in ended at start when it can't be renewed",
    "/",
    "/sign-in?notice=session.ended",
  ],
] as const) {
  test(title, async ({ page, discovery }) => {
    const web = discovery.bases.web;
    const session = {
      accessToken: `e30.${Buffer.from('{"sub":"viewer"}').toString("base64url")}.signature`,
      refreshToken: "refresh",
      // Near enough to its end that the next page renews it, which the server refuses.
      expiresAt: Date.now() + 30_000,
    };
    await page.context().addCookies([
      {
        name: "__Host-lorebay-session.0",
        value: Buffer.from(JSON.stringify(session)).toString("base64url"),
        domain: new URL(web).hostname,
        path: "/",
        secure: true,
        httpOnly: true,
      },
    ]);
    await page.goto(web + path);
    await expect(page).toHaveURL(web + target);
    await expect(
      page.getByText("This browser's sign-in ended. Sign in again."),
    ).toBeVisible();
  });
}

base(
  "web/account/accounts: Say a sign-in ended where the start page finds it refused",
  async ({ target, discovery, hostRun, signIn }) => {
    const org = await target.makeOrg(1);
    const { page } = await signIn(org, personAt(org, 0));
    hostRun.backend.set({ refusal: "session.ended" });
    await page.goto(discovery.bases.web + "/");
    await expect(page).toHaveURL(
      discovery.bases.web + "/sign-in?notice=session.ended",
    );
  },
);
