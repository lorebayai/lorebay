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
  "web/account/accounts: Clear every chunk of an ended sign-in on sign-out",
  async ({ page, discovery }) => {
    const web = discovery.bases.web;
    await page.goto(web + "/sign-in");
    const session = Buffer.from(
      JSON.stringify({
        accessToken: `e30.${Buffer.from('{"sub":"viewer"}').toString("base64url")}.signature`,
        refreshToken: "refresh",
        // Near enough to its end that the request renews it, which the server refuses.
        expiresAt: Date.now() + 30_000,
      }),
    ).toString("base64url");
    // Sign-out knows five chunk names, so a sixth goes only if it is seen on the request.
    const size = Math.ceil(session.length / 7);
    await page.context().addCookies(
      Array.from({ length: 7 }, (_, index) => ({
        name: `__Host-lorebay-session.${String(index)}`,
        value: session.slice(index * size, (index + 1) * size),
        domain: new URL(web).hostname,
        path: "/",
        secure: true,
        httpOnly: true,
      })),
    );

    const status = await page.evaluate(async (url) => {
      const headers = { "X-Lorebay-Request": "1" };
      return (await fetch(url, { method: "POST", headers })).status;
    }, web + "/web/sign-out");

    expect(status).toBe(204);
    expect(await page.context().cookies(web)).toEqual([]);
  },
);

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

function seedSession(web: string, sub: string) {
  const session = {
    accessToken: `e30.${Buffer.from(JSON.stringify({ sub })).toString("base64url")}.signature`,
    refreshToken: "old-refresh",
    expiresAt: Date.now() + 3_600_000,
  };
  return {
    name: "__Host-lorebay-session.0",
    value: Buffer.from(JSON.stringify(session)).toString("base64url"),
    domain: new URL(web).hostname,
    path: "/",
    secure: true,
    httpOnly: true,
  };
}

test("web/account/accounts: Forward provider callback errors without showing provider text", async ({
  page,
  discovery,
  hostRun,
}) => {
  const web = discovery.bases.web;
  const text = "provider-only-detail";
  await page.context().addCookies([
    {
      name: "__Host-lorebay-session-oidc",
      value: "verifier",
      domain: new URL(web).hostname,
      path: "/",
      secure: true,
      httpOnly: true,
    },
  ]);
  await page.goto(
    `${web}/auth/callback?state=ok&error=not_allowed&error_description=${text}`,
  );
  await expect(page).toHaveURL(`${web}/sign-in?notice=sign_up.not_allowed`);
  expect(
    (await page.context().cookies(web)).find(
      ({ name }) => name === "__Host-lorebay-session-oidc",
    ),
  ).toBeUndefined();
  await expect(
    page.getByText(
      "Sign-up is open only to addresses this server’s admins added.",
    ),
  ).toBeVisible();
  await expect(page.getByText(text)).toHaveCount(0);
  expect(hostRun.backend.calls).toContainEqual({
    call: "exchangeOidcCode",
    code: "",
    state: "ok",
    error: "not_allowed",
    errorDescription: text,
  });

  for (const query of [
    "",
    "?state=wrong&error=not_allowed",
    "?state=ok&error=unknown_error",
  ]) {
    await page.goto(`${web}/auth/callback${query}`);
    await expect(page).toHaveURL(`${web}/sign-in?notice=sign_in.not_finished`);
    await expect(
      page.getByText("That sign-in didn't finish. Try again."),
    ).toBeVisible();
  }
});

test("web/account/accounts: End the replaced session at a second step and keep it on cancel", async ({
  page,
  discovery,
  hostRun,
}) => {
  const web = discovery.bases.web;
  const oldCookie = seedSession(web, "old-viewer");
  await page.context().addCookies([oldCookie]);

  await page.goto(`${web}/auth/callback?state=ok&error=access_denied`);
  await expect(page).toHaveURL(`${web}/sign-in?notice=sign_in.not_finished`);
  expect(hostRun.backend.counts.signOut).toBe(0);
  expect(
    (await page.context().cookies(web)).find(
      ({ name }) => name === oldCookie.name,
    )?.value,
  ).toBe(oldCookie.value);

  await page.goto(`${web}/auth/callback?state=ok&code=second-step`);
  await expect(page).toHaveURL(`${web}/sign-in/second-step`);
  expect(hostRun.backend.counts.signOut).toBe(1);
  expect(
    (await page.context().cookies(web)).find(
      ({ name }) => name === oldCookie.name,
    )?.value,
  ).not.toBe(oldCookie.value);

  await page.context().addCookies([oldCookie]);
  await page.goto(`${web}/sign-in?fresh=1`);
  await page
    .getByLabel("Email", { exact: true })
    .fill("second-step@example.com");
  await page.getByLabel("Password", { exact: true }).fill("some-password");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page).toHaveURL(`${web}/sign-in/second-step`);
  expect(hostRun.backend.counts.signOut).toBe(2);
  expect(
    (await page.context().cookies(web)).find(
      ({ name }) => name === oldCookie.name,
    )?.value,
  ).not.toBe(oldCookie.value);
});
