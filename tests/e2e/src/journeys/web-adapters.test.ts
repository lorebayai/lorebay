import { at } from "../address";
import { expect, test } from "../fixtures";

test("web/account/accounts: The web session adapter passes its cases", async ({
  target,
  discovery,
  openContext,
}) => {
  const { deviceCookie, isSessionCookie, tenantCookie, webSessionCases } =
    await import("@lorebay/web/conformance");
  const { auth, session } = await target.webAdapters(await target.makeOrg(1));
  for (const conformanceCase of webSessionCases(session)) {
    await test.step(conformanceCase.name, () => conformanceCase.run());
  }
  await test.step("clears the browser session after a refused refresh", async () => {
    const expiring = await session.expiring();
    await auth.adapter.signOut(expiring);
    const web = discovery.bases.web;
    const cookieUrl = new URL("/", web);
    // Playwright derives Secure from the cookie URL even for loopback hosts.
    cookieUrl.protocol = "https:";
    const device =
      expiring[deviceCookie] ?? "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
    const context = await openContext();
    await context.addCookies(
      Object.entries({
        ...expiring,
        [deviceCookie]: device,
        [tenantCookie]: "00000000-0000-4000-8000-000000000001",
      }).map(([name, value]) => ({
        name,
        value,
        url: cookieUrl.href,
        httpOnly: true,
        secure: true,
        sameSite: "Lax",
      })),
    );
    const page = await context.newPage();
    await page.goto(at(web, "sign-in").href);
    const remaining = await context.cookies(web);
    const names = remaining.map(({ name }) => name);
    expect(names.filter(isSessionCookie)).toEqual([]);
    expect(names).not.toContain(tenantCookie);
    expect(remaining.find(({ name }) => name === deviceCookie)?.value).toBe(
      device,
    );
  });
});

test("web/account/accounts: The web auth adapter passes its cases", async ({
  target,
}) => {
  const { webAuthCases } = await import("@lorebay/web/conformance");
  const { auth } = await target.webAdapters(await target.makeOrg(1));
  if (test.needs("sign_in_methods.oidc")) {
    expect(
      auth.oidcProvider,
      "The OIDC case needs a configured provider.",
    ).toBeTruthy();
  } else {
    await test.step("refuses an unavailable OIDC sign-in", async () => {
      const answer = await auth.adapter.signIn({
        method: "oidc",
        provider: "unavailable",
        next: "/",
      });
      expect(
        answer,
        "The adapter must refuse a sign-in method the server does not offer.",
      ).toMatchObject({
        kind: "refused",
        code: "server.feature_unsupported",
      });
    });
  }
  for (const conformanceCase of webAuthCases(auth)) {
    await test.step(conformanceCase.name, () => conformanceCase.run());
  }
});
