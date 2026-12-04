"use server";

import { host } from "@host";
import { z } from "zod";

import {
  createAccount,
  resendConfirmation,
  startOidc,
} from "../../api/accounts";
import { releasedSurfaces } from "../../api/discovery";
import { isReleased } from "../../release";
import type { SetupLinkContext } from "../../server/auth";
import { call, newIdempotencyKey } from "../../server/caller";
import { signUpOffered } from "../../server/account-document";
import { readAccountDiscovery } from "../../server/discovery";
import { getViewer } from "../../server/session";
import {
  emailInput,
  signUpInput,
} from "../../views/account/accounts/sign-up/account-validation";
import {
  authAccess,
  formFields,
  formText,
  localAuthAction,
  opaqueCode,
  refused,
  returnPath,
  validationFailure,
  type AuthFlow,
  type AuthState,
} from "../auth/auth-action";

type Draft = {
  name?: string;
  email?: string;
  username?: string;
  timeZone?: string;
};
export type SignUpResult = AuthState<AuthFlow, Draft> & {
  receipt?: boolean;
  resend?: "sent" | "failed";
  emailLink?: boolean;
};

const identity = signUpInput.extend({
  username: z.string().trim().min(1, "Enter a username."),
  timeZone: z
    .string()
    .trim()
    .refine((value) => {
      try {
        new Intl.DateTimeFormat("en", { timeZone: value });
        return Boolean(value);
      } catch {
        return false;
      }
    }, "Enter a time zone like Europe/Berlin or UTC."),
});

export async function signUpAction(
  next: string | undefined,
  setup: SetupLinkContext | undefined,
  previous: SignUpResult | null,
  form: FormData,
): Promise<SignUpResult> {
  const route = setup ? "setup_link" : "sign_up";
  if (!(await authAccess(route)) || (setup && (await getViewer())))
    return { ok: false, code: "unavailable" };
  const discovery = await readAccountDiscovery();
  const capabilities = discovery.capabilities;
  const methods = capabilities.sign_in_methods;
  const released = releasedSurfaces(discovery);
  if (!signUpOffered(discovery, Boolean(setup)))
    return { ok: false, code: "sign_up.not_allowed" };

  const nextPath = returnPath(next);
  const intent = formText(form, "intent");
  if (form.has("intent") && !intent)
    return { ok: false, code: "validation.failed" };
  const receipt = { route, next, setupCode: setup?.code } as const;
  const draft: Draft = {
    name: formText(form, "name"),
    email: formText(form, "email"),
    username: formText(form, "username"),
    timeZone: formText(form, "timeZone"),
  };

  if (intent === "resend") {
    const input = resendConfirmation.input.safeParse({ email: draft.email });
    if (!input.success) return { ok: false, code: "validation.failed", draft };
    try {
      await call(resendConfirmation, input.data, {
        idempotencyKey: newIdempotencyKey(),
      });
      return {
        ok: true,
        value: { kind: "email_sent" },
        draft: previous?.draft ?? draft,
        receipt: true,
        resend: "sent",
      };
    } catch (error) {
      return {
        ...refused(error),
        draft: previous?.draft ?? draft,
        receipt: true,
        resend: "failed",
      };
    }
  }

  if (intent === "oidc") {
    const input = startOidc.input.safeParse({
      provider: formText(form, "provider"),
      next: nextPath,
    });
    if (
      setup ||
      !isReleased("sign_in", released) ||
      !isReleased("social_sign_in", released) ||
      !input.success ||
      !methods.oidc.some(({ id }) => id === input.data.provider)
    )
      return { ok: false, code: "unavailable" };
    return localAuthAction(
      () => host.auth.signIn({ method: "oidc", ...input.data }),
      { device: true },
    );
  }
  if (intent === "email_link" || intent === "resend_email_link") {
    if (setup || !methods.email_link || !isReleased("sign_in", released))
      return { ok: false, code: "unavailable", draft };
    const input = z
      .object({ email: emailInput })
      .safeParse({ email: draft.email ?? "" });
    if (!input.success) return { ...validationFailure(input.error), draft };
    const result = await localAuthAction(
      () =>
        host.auth.signIn({
          method: "email_link",
          email: input.data.email,
          next: nextPath,
        }),
      { device: true, receipt: { ...receipt, signInLink: true } },
    );
    return {
      ...result,
      draft,
      receipt:
        intent === "resend_email_link" ||
        (result.ok && result.value.kind === "email_sent"),
      emailLink: true,
      resend:
        intent === "resend_email_link"
          ? result.ok
            ? "sent"
            : "failed"
          : undefined,
    };
  }

  if (intent !== undefined) return { ok: false, code: "unavailable", draft };
  const check = z
    .object({ botCheck: opaqueCode.optional() })
    .safeParse(formFields(form, ["botCheck"]));
  if (!check.success || (capabilities.bot_check && !check.data.botCheck))
    return { ok: false, code: "bot_check.failed", draft };
  const botCheck = capabilities.bot_check ? check.data.botCheck : undefined;
  if (capabilities.flow_modes.sign_up === "hosted") {
    return localAuthAction(
      () =>
        host.auth.handOffSignUp(
          { mode: "hosted", next: nextPath, ...(botCheck && { botCheck }) },
          setup,
        ),
      { device: true, receipt },
    );
  }

  const formInput = identity.safeParse({
    name: draft.name ?? "",
    email: draft.email ?? "",
    username: draft.username ?? "",
    timeZone: draft.timeZone ?? "",
    password: formText(form, "password") ?? "",
  });
  if (!formInput.success)
    return { ...validationFailure(formInput.error), draft };
  const input = createAccount.input.parse({
    name: formInput.data.name,
    email: formInput.data.email,
    password: formInput.data.password,
    username: formInput.data.username,
    time_zone: formInput.data.timeZone,
    bot_check: botCheck,
    code: setup?.code,
  });
  const result = await localAuthAction(
    () =>
      host.auth.handOffSignUp(
        {
          name: input.name,
          email: input.email,
          password: input.password,
          username: input.username,
          timeZone: input.time_zone,
          ...(botCheck && { botCheck }),
        },
        setup,
      ),
    { device: true, receipt },
  );
  return {
    ...result,
    draft,
    receipt: result.ok && result.value.kind === "email_sent",
  };
}
