import { expect, test } from "../fixtures";

test("web/account/accounts: The web session adapter passes its cases", async ({
  target,
}) => {
  const { webSessionCases } = await import("@lorebay/web/conformance");
  const { session } = await target.webAdapters(await target.makeOrg(1));
  for (const conformanceCase of webSessionCases(session)) {
    await test.step(conformanceCase.name, () => conformanceCase.run());
  }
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
