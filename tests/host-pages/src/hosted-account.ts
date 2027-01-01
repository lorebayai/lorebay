import "server-only";
import { createSession } from "@lorebay/web/api";
import {
  call,
  cookieChange,
  encodeSessionCookies,
  getConfig,
  newIdempotencyKey,
  ossAuth,
  recoveryCookie,
  webAddress,
  WebApiError,
  type AuthRefusal,
  type WebAuth,
} from "@lorebay/web/server";

/** Sends what the adapter received to the fixture backend, where the journey reads it. */
async function record(call: string, input: object): Promise<void> {
  await fetch(new URL("/v1/fixture/account", getConfig().api.url), {
    method: "POST",
    body: JSON.stringify({ call, ...input }),
  });
}

const proof: AuthRefusal["changes"] = {
  cookies: [
    {
      name: "lorebay-fixture-proof",
      value: "proof",
      maxAge: 600,
      httpOnly: true,
      secure: true,
      sameSite: "lax",
      path: "/",
    },
  ],
  headers: {},
};

const dead = { code: "sign_in.failed", sentence: "That link didn't work." };

const longRecoveryEmail =
  "aleksandra.wisniewska-kowalczyk.engineering-operations@rowanfield-international.example";

const refusals: Partial<Record<string, typeof dead>> = {
  dead,
  unsaved: {
    code: "sign_up.password_unsaved",
    sentence:
      "We couldn't finish setting up your account. Your password may not be saved.",
  },
  blocked: {
    code: "sign_up.not_allowed",
    sentence: "Ask your admin to let you in.",
  },
};

/** What the account store answers a confirmed link's code with. */
function linkTokens(sub = "viewer") {
  const subject = Buffer.from(JSON.stringify({ sub }));
  return {
    accessToken: `e30.${subject.toString("base64url")}.signature`,
    refreshToken: "refresh",
    expiresAt: Date.now() + 3_600_000,
  };
}

/** Opens a confirmed recovery link's session and keeps its reference. */
async function confirmRecovery(account?: string) {
  const tokens = linkTokens(account);
  const linkEnd = new Date(Date.now() + 600_000).toISOString();
  // This is the token's first request, and nothing later extends the end it sends.
  const proof = await call(
    createSession,
    { method: "hosted", recovery_expires_at: linkEnd },
    { token: tokens.accessToken, idempotencyKey: newIdempotencyKey() },
  );
  const session = encodeSessionCookies(tokens);
  if (!session || !proof.recovery_reference || !proof.recovery_expires_at)
    return { kind: "refused" as const, ...dead };
  const left = Date.parse(proof.recovery_expires_at) - Date.now();
  const reference = cookieChange(
    recoveryCookie,
    proof.recovery_reference,
    Math.floor(left / 1000),
  );
  return {
    kind: "signed_in" as const,
    changes: { cookies: [...session, reference], headers: {} },
    next: "/forgot-password/new-password",
  };
}

/** An account store on a hosted platform, which holds every sign-in until the address is confirmed. */
export const hostedAccountAuth: WebAuth = {
  ...ossAuth,
  async exchangeOidcCode(callback) {
    await record("exchangeOidcCode", {
      code: callback.code,
      state: callback.state,
      error: callback.error,
      errorDescription: callback.errorDescription,
    });
    if (callback.state === "ok" && callback.error === "not_allowed")
      return {
        kind: "refused",
        code: "sign_up.not_allowed",
        sentence: "Ask your admin to let you in.",
        changes: {
          cookies: [cookieChange("__Host-lorebay-session-oidc", "", 0)],
          headers: {},
        },
      };
    if (callback.state === "ok" && callback.code === "second-step")
      return {
        kind: "next_page",
        page: "second_step",
        address: webAddress(getConfig().bases, "/sign-in/second-step").href,
        changes: {
          cookies: encodeSessionCookies(linkTokens()) ?? [],
          headers: {},
        },
      };
    return {
      kind: "refused",
      code: "sign_in.not_finished",
      sentence: "Sign-in didn't finish.",
    };
  },
  async handOffSignUp(form) {
    await record("handOffSignUp", { form });
    return {
      kind: "next_page",
      page: "check_email",
      address: webAddress(getConfig().bases, "/sign-up").href,
      signUp: "receipt-1",
    };
  },
  async resendConfirmation(form, cookies) {
    await record("resendConfirmation", { form, cookies });
    if (form.email.startsWith("limited"))
      return {
        kind: "refused",
        code: "rate.limited",
        sentence: "Try again in 40 minutes.",
      };
    return { kind: "sent" };
  },
  async recover(form) {
    await record("recover", { form });
    if (form.step === "new_password") return ossAuth.recover(form);
    if (form.step === "hosted_start")
      return {
        kind: "next_page",
        page: "check_email",
        address: webAddress(getConfig().bases, "/forgot-password").href,
      };
    if (form.step !== "confirm_link") return { kind: "refused", ...dead };
    if (form.code === "reset") return confirmRecovery();
    if (form.code === "reset-other") return confirmRecovery("another");
    if (form.code === "reset-long") return confirmRecovery("long");
    if (form.code === "not-known") return confirmRecovery();
    if (form.code === "mismatch") return confirmRecovery("another");
    if (form.code === "joined")
      return {
        kind: "signed_in",
        changes: {
          cookies: encodeSessionCookies(linkTokens()) ?? [],
          headers: {},
        },
        next: "/",
      };
    if (form.code === "throws")
      // A thrown API problem, which the page must not read as an answer.
      throw new WebApiError(500, "sign_in.failed", "problem");
    if (form.kind === "email_change" && form.code === "confirmed")
      return { kind: "email_confirmed" };
    if (form.kind === "email_change" && form.code === "other")
      return { kind: "email_confirmed", otherAddressPending: true };
    const refusal = form.kind === "sign_up" ? refusals[form.code] : dead;
    if (refusal) return { kind: "refused", ...refusal };
    if (form.name === "Refused")
      return {
        kind: "refused",
        code: "validation.failed",
        sentence: "Use another name.",
        field: "name",
        changes: proof,
      };
    return {
      kind: "signed_in",
      changes: { cookies: [], headers: {} },
      next: "/sign-in",
    };
  },
  // Skip record() so reading a link leaves existing call-count assertions unchanged.
  async readRecoveryLink(code) {
    switch (code) {
      case "reset": {
        const response = await fetch(
          new URL(
            `/v1/fixture/recovery-state?code=${encodeURIComponent(code)}`,
            getConfig().api.url,
          ),
        );
        const state = (await response.json()) as { used?: boolean };
        return state.used
          ? { kind: "ended" }
          : {
              kind: "live",
              email: "elena@rowanfield.example",
              accountId: "viewer",
            };
      }
      case "mismatch":
        return {
          kind: "live",
          email: "elena@rowanfield.example",
          accountId: "viewer",
        };
      case "reset-other":
        return {
          kind: "live",
          email: "jordan@rowanfield.example",
          accountId: "another",
        };
      case "reset-long":
        return {
          kind: "live",
          email: longRecoveryEmail,
          accountId: "long",
        };
      case "dead":
        return { kind: "ended" };
      default:
        return { kind: "not_known" };
    }
  },
  async signIn(form) {
    await record("signIn", { form });
    // The fixture's person is confirmed; every other address is not yet.
    if (form.method === "password" && form.login === "person@example.com")
      return ossAuth.signIn(form);
    if (form.method === "password" && form.login === "second-step@example.com")
      return {
        kind: "next_page",
        page: "second_step",
        address: webAddress(getConfig().bases, "/sign-in/second-step").href,
        changes: {
          cookies: encodeSessionCookies(linkTokens()) ?? [],
          headers: {},
        },
      };
    if (form.botCheck === "refused")
      return {
        kind: "refused",
        code: "bot_check.failed",
        sentence:
          "We couldn't finish the security check. Your details are kept.",
      };
    return {
      kind: "refused",
      code: "sign_in.email_unconfirmed",
      sentence: "Confirm your email first.",
      changes: proof,
    };
  },
};
