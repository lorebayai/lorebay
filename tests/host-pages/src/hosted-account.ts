import "server-only";
import {
  cookieChange,
  getConfig,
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

/** Signs the fixture's person in and keeps a recovery's reference, as a confirmed link does. */
async function confirmRecovery() {
  const answer = await ossAuth.signIn({
    method: "password",
    login: "person@example.com",
    password: "fixture-password",
    next: "/forgot-password/new-password",
  });
  if (answer.kind !== "signed_in") return answer;
  const reference = cookieChange(recoveryCookie, "reference-1", 600);
  return {
    ...answer,
    changes: {
      ...answer.changes,
      cookies: [...answer.changes.cookies, reference],
    },
  };
}

/** An account store on a hosted platform, which holds every sign-in until the address is confirmed. */
export const hostedAccountAuth: WebAuth = {
  ...ossAuth,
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
    if (form.code === "throws")
      // A thrown API problem, which the page must not read as an answer.
      throw new WebApiError(500, "sign_in.failed", "problem");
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
  async signIn(form) {
    await record("signIn", { form });
    return {
      kind: "refused",
      code: "sign_in.email_unconfirmed",
      sentence: "Confirm your email first.",
      changes: proof,
    };
  },
};
