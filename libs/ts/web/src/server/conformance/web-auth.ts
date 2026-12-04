import "server-only";

import type { WebAuth } from "../auth";
import {
  cookieMaxAge,
  deviceCookie,
  sessionCookie,
  tenantCookie,
} from "../session-cookie";
import {
  check,
  checkClears,
  checkCookieAttributes,
  checkSessionWrites,
  isSessionCookie,
  type ConformanceCase,
} from "./cases";

/** Supplies a host's adapter and account fixtures to the auth journeys. */
export interface WebAuthHarness {
  adapter: WebAuth;
  web: string;
  login: string;
  password: string;
  wrongPassword: string;
  secondStep: boolean;
  /** A provider ID configured for this host's OIDC sign-in. */
  oidcProvider: string;
  /** Runs with sign-out forced to fail, verifies the server refused, and restores the fixture even if the run throws. */
  withSignOutRefused(run: () => Promise<void>): Promise<void>;
}

async function passwordSignIn(h: WebAuthHarness, next: string) {
  const answer = await h.adapter.signIn({
    method: "password",
    login: h.login,
    password: h.password,
    next,
  });
  check(
    answer.kind === "signed_in",
    "Valid credentials open a browser session.",
  );
  return answer;
}

async function signOut(h: WebAuthHarness, refused: boolean): Promise<void> {
  const { changes } = await passwordSignIn(h, "/");
  const session = changes.cookies.filter(({ name }) => isSessionCookie(name));
  checkSessionWrites(session);
  const sessionNames = session.map(({ name }) => name);

  const cookies = {
    [deviceCookie]: "a".repeat(64),
    [tenantCookie]: "00000000-0000-4000-8000-000000000001",
    ...Object.fromEntries(
      changes.cookies
        .filter(({ maxAge }) => maxAge > 0)
        .map(({ name, value }) => [name, value]),
    ),
  };
  let checked = false;
  const clear = async () => {
    const result = await h.adapter.signOut(cookies);
    checkClears(result.cookies, [...sessionNames, tenantCookie]);
    checked = true;
  };

  if (refused) {
    await h.withSignOutRefused(clear);
    check(
      checked,
      "A server refusal must still reach the browser cookie clears.",
    );
  } else {
    await clear();
  }
}

function unsupportedSecondStepCases(
  adapter: WebAuth,
): readonly ConformanceCase[] {
  const code = { code: "000000", backup: false };
  const writes = [
    ["verifySecondStep", () => adapter.verifySecondStep(code)],
    ["setUpSecondStep", () => adapter.setUpSecondStep({ code: code.code })],
    ["newBackupCodes", () => adapter.newBackupCodes(code)],
    ["turnOffSecondStep", () => adapter.turnOffSecondStep(code)],
  ] as const;

  return [
    {
      name: "readSecondStep gives the unsupported refusal",
      async run() {
        try {
          await adapter.readSecondStep();
        } catch (refusal) {
          check(
            typeof refusal === "object" &&
              refusal !== null &&
              "kind" in refusal &&
              refusal.kind === "refused" &&
              "code" in refusal &&
              refusal.code === "server.feature_unsupported" &&
              "sentence" in refusal &&
              refusal.sentence === "This Lorebay server doesn't support this.",
            "A store without second step must give the structured unsupported refusal.",
          );
          return;
        }
        check(
          false,
          "A store without second step cannot supply second-step state.",
        );
      },
    },
    ...writes.map(([name, call]) => ({
      name: `${name} refuses an unsupported second step`,
      async run() {
        const result = await call();
        check(
          result.kind === "refused",
          "A store without second step must refuse its changes.",
        );
      },
    })),
  ];
}

/** Checks password and OIDC sign-in, sign-out, and unsupported second-step calls. */
export function webAuthCases(h: WebAuthHarness): readonly ConformanceCase[] {
  return [
    {
      name: "signs in with a password and keeps the web return path",
      async run() {
        const basePath = new URL(h.web).pathname.replace(/\/$/, "");
        const next = `${basePath}/inbox?namespace=team#waiting`;
        const answer = await passwordSignIn(h, next);

        checkSessionWrites(
          answer.changes.cookies.filter(({ name }) => name !== deviceCookie),
        );
        check(
          answer.next === next,
          "Sign-in keeps the requested page, query and fragment.",
        );
      },
    },
    {
      name: "redirects an off-site return path to the start page",
      async run() {
        const answer = await passwordSignIn(h, "//evil.example");
        check(
          answer.next === "/",
          "Sign-in cannot send the browser off the web base.",
        );
      },
    },
    {
      name: "refuses a wrong password without naming the account",
      async run() {
        const answer = await h.adapter.signIn({
          method: "password",
          login: h.login,
          password: h.wrongPassword,
          next: "/",
        });
        check(
          answer.kind === "refused" && answer.code === "sign_in.failed",
          "A wrong password must give the shared sign-in refusal.",
        );
        const identifier = h.login.includes("@") ? "email" : "username";
        check(
          answer.sentence === `That ${identifier} and password don't match.`,
          "The refusal must give the generic sentence for the submitted login kind.",
        );
      },
    },
    {
      name: "starts OIDC with a protected verifier cookie",
      async run() {
        const answer = await h.adapter.signIn({
          method: "oidc",
          provider: h.oidcProvider,
          next: "/",
        });
        check(
          answer.kind === "next_page" &&
            answer.page === "oidc" &&
            answer.address.trim().length > 0,
          "The browser needs the configured provider's authorization address.",
        );
        const verifier = answer.changes?.cookies.find(
          ({ name }) =>
            name.startsWith(sessionCookie) && !isSessionCookie(name),
        );
        check(
          verifier !== undefined && verifier.value.length > 0,
          "OIDC needs a separate PKCE verifier cookie.",
        );
        checkCookieAttributes(verifier);
        check(
          verifier.maxAge === cookieMaxAge,
          "The verifier uses the shared cookie lifetime.",
        );
      },
    },
    {
      name: "clears the session and namespace on sign-out",
      run: () => signOut(h, false),
    },
    {
      name: "clears the session and namespace after a sign-out refusal",
      run: () => signOut(h, true),
    },
    ...(h.secondStep ? [] : unsupportedSecondStepCases(h.adapter)),
  ];
}
