import { randomBytes } from "node:crypto";

import { discoverySchema } from "@lorebay/web/api";
import type {
  CookieChange,
  SessionCookies,
  WebAuthHarness,
  WebSessionHarness,
} from "@lorebay/web/conformance";

import { loginOf, type Org, type Target } from "../target";
import { webEnvironment } from "./server";

type Addresses = Parameters<typeof webEnvironment>[0];

const userAgent = "Lorebay journeys";
let configuredWeb: string | undefined;

function liveCookies(writes: readonly CookieChange[]): SessionCookies {
  return Object.fromEntries(
    writes
      .filter(({ maxAge }) => maxAge > 0)
      .map(({ name, value }) => [name, value]),
  );
}

/** Supplies the same adapters and listener addresses as the app. */
export async function webAdapters(
  org: Org,
  at: Addresses,
): ReturnType<Target["webAdapters"]> {
  const person = org.people[0];
  if (!person) throw new Error("Web adapter cases need an org with a person");

  // The shared web configuration is read once per worker.
  if (configuredWeb !== undefined && configuredWeb !== at.web) {
    throw new Error("Web adapter cases need a separate worker for each server");
  }
  configuredWeb = at.web;
  delete process.env.WEB__BASES__PREVIEWS;
  const env = webEnvironment(at);
  Object.assign(process.env, env);
  const endSession = `${env.WEB__API__URL}/v1/sign-in`;

  const {
    clearConfig,
    deviceCookie,
    encodeSessionCookies,
    ossAuth,
    ossSession,
    sessionCookie,
    withRequest,
  } = await import("@lorebay/web/conformance");
  const response = await fetch(`${at.web}/v1/discovery`);
  if (!response.ok)
    throw new Error(`Discovery answered HTTP ${String(response.status)}`);
  const { bases, capabilities } = discoverySchema.parse(await response.json());
  const login = loginOf(person);
  const { password } = person;
  const headers = new Headers({ "user-agent": userAgent });
  const inRequest = <T>(run: () => T, cookies: SessionCookies = {}) =>
    withRequest({ headers, cookies }, run);

  async function signedIn(): Promise<SessionCookies> {
    const answer = await inRequest(() =>
      ossAuth.signIn({
        method: "password",
        login,
        password,
        next: "/",
      }),
    );
    if (answer.kind !== "signed_in")
      throw new Error("The session fixture needs a successful sign-in");
    return liveCookies(answer.changes.cookies);
  }

  const session: WebSessionHarness = {
    adapter: {
      read: (cookies) => inRequest(() => ossSession.read(cookies), cookies),
      refresh: (cookies, requestHeaders) =>
        inRequest(() => ossSession.refresh(cookies, requestHeaders), cookies),
      clear: (cookies) => inRequest(() => ossSession.clear(cookies), cookies),
    },
    signedIn,
    async withRefreshCapture(trustedHops, run) {
      const originalFetch = globalThis.fetch;
      const previousHops = process.env.WEB__PROXY__TRUSTED_HOPS;
      const refreshUrl = `${env.WEB__API__URL}/v1/me/sessions/refresh`;
      let captured: Headers | undefined;
      process.env.WEB__PROXY__TRUSTED_HOPS = String(trustedHops);
      clearConfig();
      globalThis.fetch = (input, init) => {
        const url = input instanceof Request ? input.url : input.toString();
        const method =
          init?.method ?? (input instanceof Request ? input.method : "GET");
        if (method === "POST" && url === refreshUrl) {
          captured = new Headers(
            init?.headers ??
              (input instanceof Request ? input.headers : undefined),
          );
        }
        return originalFetch(input, init);
      };
      try {
        await run();
        if (!captured)
          throw new Error(
            "The refresh case needs to reach the refresh request",
          );
        return captured;
      } finally {
        globalThis.fetch = originalFetch;
        if (previousHops === undefined)
          delete process.env.WEB__PROXY__TRUSTED_HOPS;
        else process.env.WEB__PROXY__TRUSTED_HOPS = previousHops;
        clearConfig();
      }
    },
    async expiring() {
      const cookies = await signedIn();
      const chunks = Object.entries(cookies)
        .filter(([name]) => name.startsWith(`${sessionCookie}.`))
        .toSorted(
          ([left], [right]) =>
            Number(left.slice(sessionCookie.length + 1)) -
            Number(right.slice(sessionCookie.length + 1)),
        );
      const encoded = chunks.map(([, value]) => value).join("");
      const payload = JSON.parse(
        Buffer.from(encoded, "base64url").toString("utf8"),
      ) as Parameters<typeof encodeSessionCookies>[0];
      const writes = encodeSessionCookies({
        ...payload,
        expiresAt: Date.now() + 1_000,
      });
      const device = cookies[deviceCookie];
      if (!writes || !device)
        throw new Error("Renewal needs a session stored with its device");
      return { ...liveCookies(writes), [deviceCookie]: device };
    },
    async ended() {
      const cookies = await signedIn();
      const state = await inRequest(() => ossSession.read(cookies), cookies);
      if (state.kind !== "signed_in")
        throw new Error("Ending a session needs its access token");
      const result = await fetch(endSession, {
        method: "DELETE",
        headers: {
          authorization: `Bearer ${state.accessToken}`,
          "user-agent": userAgent,
        },
      });
      if (!result.ok)
        throw new Error(
          `Ending the session answered HTTP ${String(result.status)}`,
        );
      return cookies;
    },
  };

  const auth: WebAuthHarness = {
    adapter: {
      signIn: (form) => inRequest(() => ossAuth.signIn(form)),
      exchangeOidcCode: (callback) =>
        inRequest(() => ossAuth.exchangeOidcCode(callback), callback.cookies),
      handOffSignUp: (form, setupLink) =>
        inRequest(() => ossAuth.handOffSignUp(form, setupLink)),
      resendConfirmation: (form, cookies) =>
        inRequest(() => ossAuth.resendConfirmation(form, cookies), cookies),
      recover: (form) => inRequest(() => ossAuth.recover(form)),
      readRecoveryReference: (cookies) =>
        inRequest(() => ossAuth.readRecoveryReference(cookies), cookies),
      resumeSecondStep: () => inRequest(() => ossAuth.resumeSecondStep()),
      verifySecondStep: (code) =>
        inRequest(() => ossAuth.verifySecondStep(code)),
      readSecondStep: () => inRequest(() => ossAuth.readSecondStep()),
      setUpSecondStep: (step) => inRequest(() => ossAuth.setUpSecondStep(step)),
      newBackupCodes: (code) => inRequest(() => ossAuth.newBackupCodes(code)),
      turnOffSecondStep: (code) =>
        inRequest(() => ossAuth.turnOffSecondStep(code)),
      signOut: (cookies) => inRequest(() => ossAuth.signOut(cookies), cookies),
    },
    web: bases.web,
    login,
    password,
    wrongPassword: randomBytes(24).toString("base64url"),
    secondStep: capabilities.account.includes("second_step"),
    oidcProvider: capabilities.sign_in_methods.oidc[0]?.id,
    async withSignOutRefused(run) {
      const originalFetch = globalThis.fetch;
      let refusals = 0;
      globalThis.fetch = (input, init) => {
        const url = input instanceof Request ? input.url : input.toString();
        const method =
          init?.method ?? (input instanceof Request ? input.method : "GET");
        if (method === "DELETE" && url === endSession) {
          refusals += 1;
          return Promise.resolve(
            new Response(
              JSON.stringify({ code: "server.timeout", status: 503 }),
              {
                status: 503,
                headers: { "Content-Type": "application/problem+json" },
              },
            ),
          );
        }
        return originalFetch(input, init);
      };
      try {
        await run();
        if (refusals === 0)
          throw new Error(
            "The refusal case needs to reach the sign-out request",
          );
      } finally {
        globalThis.fetch = originalFetch;
      }
    },
  };
  return { session, auth };
}
