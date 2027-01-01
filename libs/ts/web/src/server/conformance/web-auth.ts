import "server-only";

import type { SecondStepAnswer, WebAuth } from "../auth";
import {
  cookieMaxAge,
  deviceCookie,
  sessionCookie,
  recoveryCookie,
  tenantCookie,
  type CookieChange,
  type SessionCookies,
} from "../session-cookie";
import {
  check,
  checkClears,
  checkSessionWrites,
  hasCookieAttributes,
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
  oidcProvider?: string;
  /** Required when `secondStep` is true (omitted when false). */
  secondStepRefusals?: {
    /** Calls a second-step write with a wrong code and returns the adapter's answer. */
    wrongCode(): Promise<SecondStepAnswer>;
    /** Forces a lock with a retry time (restoring state afterwards) and returns the adapter's answer. */
    locked(): Promise<SecondStepAnswer>;
  };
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

function liveSessionWrites(cookies: readonly CookieChange[]): CookieChange[] {
  return cookies.filter(
    ({ name, maxAge }) => isSessionCookie(name) && maxAge > 0,
  );
}

function chunkedSession(session: readonly CookieChange[]): SessionCookies {
  const base = session.find(({ name }) => name === sessionCookie);
  const parts = base
    ? [base]
    : session.toSorted(
        (left, right) =>
          Number(left.name.slice(sessionCookie.length + 1)) -
          Number(right.name.slice(sessionCookie.length + 1)),
      );
  const value = parts.map((part) => part.value).join("");
  check(value.length > 1, "The sign-out fixture needs a session it can split.");

  // Keep the session intact and keep the new chunks within the emitted size.
  const size = Math.min(
    Math.ceil(value.length / 2),
    Math.max(...parts.map((part) => part.value.length)),
  );
  const chunks: Record<string, string> = {};
  for (let start = 0, index = 0; start < value.length; start += size, index++) {
    chunks[`${sessionCookie}.${index.toString()}`] = value.slice(
      start,
      start + size,
    );
  }
  return chunks;
}

async function signOut(h: WebAuthHarness, refused: boolean): Promise<void> {
  const { changes } = await passwordSignIn(h, "/");
  const session = liveSessionWrites(changes.cookies);
  checkSessionWrites(session);
  const chunks = chunkedSession(session);

  const cookies = {
    [deviceCookie]: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
    [tenantCookie]: "00000000-0000-4000-8000-000000000001",
    [recoveryCookie]: "reference",
    ...Object.fromEntries(
      changes.cookies
        .filter(({ name, maxAge }) => maxAge > 0 && !isSessionCookie(name))
        .map(({ name, value }) => [name, value]),
    ),
    ...chunks,
  };
  let checked = false;
  const clear = async () => {
    const result = await h.adapter.signOut(cookies);
    checkClears(result.cookies, [
      ...Object.keys(chunks),
      tenantCookie,
      recoveryCookie,
    ]);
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
    ["verifySecondStep", () => adapter.verifySecondStep(code), false],
    [
      "setUpSecondStep start",
      () => adapter.setUpSecondStep({ step: "start" }),
      true,
    ],
    [
      "setUpSecondStep first code",
      () => adapter.setUpSecondStep({ code: code.code }),
      true,
    ],
    ["newBackupCodes", () => adapter.newBackupCodes(code), true],
    ["turnOffSecondStep", () => adapter.turnOffSecondStep(code), true],
  ] as const;

  function isUnsupportedRefusal(
    refusal: unknown,
    expectReason: boolean,
  ): boolean {
    return (
      typeof refusal === "object" &&
      refusal !== null &&
      "kind" in refusal &&
      refusal.kind === "refused" &&
      "code" in refusal &&
      refusal.code === "server.feature_unsupported" &&
      "sentence" in refusal &&
      refusal.sentence === "This Lorebay server doesn't support this." &&
      (!expectReason || ("reason" in refusal && refusal.reason === "other"))
    );
  }

  const reads = [
    ["resumeSecondStep", () => adapter.resumeSecondStep()],
    ["readSecondStep", () => adapter.readSecondStep()],
  ] as const;

  return [
    ...reads.map(([name, read]) => ({
      name: `${name} gives the unsupported refusal`,
      async run() {
        try {
          await read();
        } catch (refusal) {
          check(
            isUnsupportedRefusal(refusal, false),
            "A store without second step must give the structured unsupported refusal.",
          );
          return;
        }
        check(
          false,
          "A store without second step cannot supply second-step state.",
        );
      },
    })),
    ...writes.map(([name, call, expectReason]) => ({
      name: `${name} refuses an unsupported second step`,
      async run() {
        const result = await call();
        check(
          isUnsupportedRefusal(result, expectReason),
          expectReason
            ? "A store without second step must give the structured unsupported refusal with reason other."
            : "A store without second step must give the structured unsupported refusal.",
        );
      },
    })),
  ];
}

function secondStepRefusalCases(
  probes: WebAuthHarness["secondStepRefusals"],
): readonly ConformanceCase[] {
  if (!probes) {
    return [
      {
        name: "supplies second-step refusal probes",
        run() {
          check(
            false,
            "A host with second step must supply secondStepRefusals.",
          );
          return Promise.resolve();
        },
      },
    ];
  }
  return [
    {
      name: "refuses a wrong second-step code with its kind",
      async run() {
        const answer = await probes.wrongCode();
        check(
          answer.kind === "refused" &&
            answer.reason === "wrong_code" &&
            answer.code.trim().length > 0 &&
            answer.sentence.trim().length > 0,
          "A wrong second-step code must answer refused with reason wrong_code, code and sentence.",
        );
      },
    },
    {
      name: "refuses a locked second-step call with its kind and retry time",
      async run() {
        const answer = await probes.locked();
        check(
          answer.kind === "refused" &&
            answer.reason === "too_many_codes" &&
            answer.code.trim().length > 0 &&
            answer.sentence.trim().length > 0 &&
            typeof answer.retryAt === "string" &&
            Number.isFinite(Date.parse(answer.retryAt)),
          "A locked second-step call must answer refused with reason too_many_codes, code, sentence and a valid retryAt.",
        );
      },
    },
  ];
}

/** Checks password and OIDC sign-in, sign-out, and supported or unsupported second-step calls. */
export function webAuthCases(h: WebAuthHarness): readonly ConformanceCase[] {
  const { oidcProvider } = h;
  return [
    {
      name: "signs in with a password and keeps the web return path",
      async run() {
        const basePath = new URL(h.web).pathname.replace(/\/$/, "");
        const next = `${basePath}/inbox?namespace=team#waiting`;
        const answer = await passwordSignIn(h, next);

        checkSessionWrites(liveSessionWrites(answer.changes.cookies));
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
    ...(oidcProvider === undefined
      ? []
      : [
          {
            name: "starts OIDC with a protected verifier cookie",
            async run() {
              const answer = await h.adapter.signIn({
                method: "oidc",
                provider: oidcProvider,
                next: "/",
                uiLocale: "en",
              });
              check(
                answer.kind === "next_page" &&
                  answer.page === "oidc" &&
                  answer.address.trim().length > 0,
                "The browser needs the configured provider's authorization address.",
              );
              check(
                answer.changes?.cookies.some(
                  (cookie) =>
                    cookie.name.startsWith(sessionCookie) &&
                    !isSessionCookie(cookie.name) &&
                    cookie.value.length > 0 &&
                    cookie.maxAge === cookieMaxAge &&
                    hasCookieAttributes(cookie),
                ) === true,
                "OIDC needs a separate PKCE verifier cookie with the shared attributes and lifetime.",
              );
            },
          },
        ]),
    {
      name: "clears the session and namespace on sign-out",
      run: () => signOut(h, false),
    },
    {
      name: "clears the session and namespace after a sign-out refusal",
      run: () => signOut(h, true),
    },
    ...(h.secondStep
      ? secondStepRefusalCases(h.secondStepRefusals)
      : unsupportedSecondStepCases(h.adapter)),
  ];
}
