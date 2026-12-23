import "server-only";
import {
  getConfig,
  ossAuth,
  webAddress,
  type WebAuth,
} from "@lorebay/web/server";

/** Sends what the adapter received to the fixture backend, where the journey reads it. */
async function record(call: string, input: object): Promise<void> {
  await fetch(new URL("/v1/fixture/account", getConfig().api.url), {
    method: "POST",
    body: JSON.stringify({ call, ...input }),
  });
}

/** An account store on a hosted platform, which holds every sign-in until the address is confirmed. */
export const hostedAccountAuth: WebAuth = {
  ...ossAuth,
  async handOffSignUp(form) {
    await record("handOffSignUp", { form });
    if (form.email.startsWith("blocked"))
      return {
        kind: "refused",
        code: "validation.failed",
        sentence: "That email address can't sign up here.",
        field: "email",
      };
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
  async signIn(form) {
    await record("signIn", { form });
    return {
      kind: "refused",
      code: "sign_in.email_unconfirmed",
      sentence: "Confirm your email first.",
      changes: {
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
      },
    };
  },
};
