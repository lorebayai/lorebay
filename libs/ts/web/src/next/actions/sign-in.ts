"use server";

import { host } from "@host";
import { z } from "zod";

import { resendConfirmation, startOidc } from "../../api/accounts";
import { releasedSurfaces } from "../../api/discovery";
import { isReleased } from "../../release";
import { call, newIdempotencyKey } from "../../server/caller";
import { readAccountDiscovery } from "../../server/discovery";
import {
  emailInput,
  signInInput,
} from "../../views/account/accounts/sign-up/account-validation";
import {
  authAccess,
  formFields,
  formText,
  localAuthAction,
  opaqueCode,
  readAuthPreamble,
  refused,
  returnPath,
  validationFailure,
  type AuthFlow,
  type AuthState,
} from "../auth/auth-action";

type Draft = {
  login?: string;
  resendFrom?: "receipt" | "sign_in";
  emailLink?: boolean;
};
export type SignInResult = AuthState<AuthFlow, Draft>;

export async function signInAction(
  next: string | undefined,
  previous: SignInResult | null,
  form: FormData,
): Promise<SignInResult> {
  const requested = formText(form, "intent");
  const login = formText(form, "login");
  const draft: Draft = { login: login ?? previous?.draft?.login };
  if (requested === "resend") {
    draft.login = formText(form, "email") ?? draft.login;
    draft.resendFrom =
      (previous?.ok && previous.value.kind === "email_sent") ||
      previous?.draft?.resendFrom === "receipt"
        ? "receipt"
        : "sign_in";
  }
  if (requested === "resend_email_link") {
    draft.resendFrom = "receipt";
    draft.emailLink = true;
  }
  const discovery = await readAuthPreamble(async () => {
    if (await authAccess("sign_in")) return readAccountDiscovery();
  });
  if (!discovery) return { ok: false, code: "unavailable", draft };
  const methods = discovery.capabilities.sign_in_methods;
  const nextPath = returnPath(next);
  const intent = requested ?? (methods.password ? "password" : "email_link");

  if (intent === "oidc") {
    const input = startOidc.input.safeParse({
      provider: formText(form, "provider"),
      next: nextPath,
    });
    if (
      !input.success ||
      !isReleased("social_sign_in", releasedSurfaces(discovery)) ||
      !methods.oidc.some(({ id }) => id === input.data.provider)
    )
      return { ok: false, code: "unavailable", draft };
    return localAuthAction(
      () => host.auth.signIn({ method: "oidc", ...input.data }),
      { device: true },
    );
  }

  if (intent === "resend") {
    const email = resendConfirmation.input.safeParse({
      email: formText(form, "email"),
    });
    if (!email.success) return { ok: false, code: "validation.failed", draft };
    draft.login = email.data.email;
    try {
      await call(resendConfirmation, email.data, {
        idempotencyKey: newIdempotencyKey(),
      });
      return { ok: true, value: { kind: "email_sent" }, draft };
    } catch (error) {
      return { ...refused(error), draft };
    }
  }

  if (
    (intent === "email_link" || intent === "resend_email_link") &&
    methods.email_link
  ) {
    const input = z
      .object({ login: emailInput })
      .safeParse({ login: login ?? "" });
    if (!input.success) return { ...validationFailure(input.error), draft };
    const result = await localAuthAction(
      () =>
        host.auth.signIn({
          method: "email_link",
          email: input.data.login,
          next: nextPath,
        }),
      { device: true, receipt: { route: "sign_in", next } },
    );
    return {
      ...result,
      draft: {
        ...draft,
        emailLink: true,
        resendFrom: intent === "resend_email_link" ? "receipt" : undefined,
      },
    };
  }

  if (intent !== "password" || !methods.password)
    return { ok: false, code: "unavailable", draft };
  const input = signInInput.safeParse({
    login: login ?? "",
    password: formText(form, "password") ?? "",
  });
  if (!input.success) return { ...validationFailure(input.error), draft };
  const check = z
    .object({ botCheck: opaqueCode.optional() })
    .safeParse(formFields(form, ["botCheck"]));
  if (
    !check.success ||
    (discovery.capabilities.bot_check && !check.data.botCheck)
  )
    return { ok: false, code: "bot_check.failed", draft };
  const result = await localAuthAction(
    () =>
      host.auth.signIn({
        method: "password",
        ...input.data,
        next: nextPath,
        ...(discovery.capabilities.bot_check &&
          check.data.botCheck && { botCheck: check.data.botCheck }),
      }),
    { device: true, receipt: { route: "sign_in", next } },
  );
  return { ...result, draft };
}
