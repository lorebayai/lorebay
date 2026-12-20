"use server";

import { host } from "@host";
import { z } from "zod";

import {
  createAccount,
  resendConfirmation,
  startOidc,
} from "../../api/accounts";
import {
  isReleased,
  releasedSurfaces,
  signUpOffered,
} from "../../capabilities";
import type { SetupLinkContext } from "../../server/auth";
import { call, newIdempotencyKey } from "../../server/caller";
import { readAccountDiscovery } from "../../server/discovery";
import { getViewer } from "../../server/session";
import {
  emailInput,
  passwordRule,
  signUpInput,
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
  name?: string;
  email?: string;
  username?: string;
  timeZone?: string;
};
export type SignUpResult = AuthState<AuthFlow | undefined, Draft> & {
  receipt?: boolean;
  signUp?: string;
  resend?: "sent" | "failed";
  emailLink?: boolean;
};

const identity = signUpInput.extend({
  password: z.string().superRefine((value, context) => {
    const length = Array.from(value.normalize("NFKC")).length;
    if (length < 12)
      context.addIssue({ code: "custom", message: passwordRule });
    if (length > 128)
      context.addIssue({
        code: "custom",
        message: "Use at most 128 characters.",
      });
  }),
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
  const signUp = opaqueCode.safeParse(previous?.signUp).data;
  const intent = formText(form, "intent");
  const alternative =
    intent === "oidc" ||
    intent === "email_link" ||
    intent === "resend_email_link";
  const saved = alternative || previous?.receipt ? previous?.draft : undefined;
  const draft: Draft = {
    name: formText(form, "name") ?? saved?.name,
    email: formText(form, "email") ?? saved?.email,
    username: formText(form, "username") ?? saved?.username,
    timeZone: formText(form, "timeZone") ?? saved?.timeZone,
  };
  const retry = { draft, signUp };
  const discovery = await readAuthPreamble(async () => {
    if ((await authAccess(route)) && !(setup && (await getViewer())))
      return readAccountDiscovery();
  });
  if (!discovery)
    return {
      ok: false,
      code: "unavailable",
      ...retry,
      receipt: previous?.receipt,
      emailLink: previous?.emailLink,
      resend:
        previous?.receipt &&
        (intent === "resend" || intent === "resend_email_link")
          ? "failed"
          : previous?.resend,
    };
  const capabilities = discovery.capabilities;
  const methods = capabilities.sign_in_methods;
  const released = releasedSurfaces(discovery);
  if (!signUpOffered(discovery, Boolean(setup)))
    return { ok: false, code: "sign_up.not_allowed", ...retry };

  const nextPath = returnPath(next);
  if (form.has("intent") && !intent)
    return { ok: false, code: "validation.failed", ...retry };
  const receipt = { route, next, setupCode: setup?.code } as const;

  if (intent === "change_email") {
    if (!previous?.receipt || !signUp)
      return { ok: false, code: "unavailable", ...retry };
    return { ok: true, value: undefined, draft: previous.draft, signUp };
  }

  if (intent === "use_suggestion") {
    const suggestion = previous?.ok === false ? previous.suggestion : undefined;
    if (!suggestion || previous?.receipt)
      return { ok: false, code: "unavailable", ...retry };
    return {
      ok: true,
      value: undefined,
      draft: { ...draft, username: suggestion },
      signUp,
    };
  }

  if (intent === "resend") {
    const input = resendConfirmation.input.safeParse({ email: draft.email });
    if (!input.success)
      return { ok: false, code: "validation.failed", ...retry };
    try {
      await call(resendConfirmation, input.data, {
        idempotencyKey: newIdempotencyKey(),
      });
      return {
        ok: true,
        value: { kind: "email_sent" },
        draft: previous?.draft ?? draft,
        receipt: true,
        signUp,
        resend: "sent",
      };
    } catch (error) {
      return {
        ...refused(error),
        draft: previous?.draft ?? draft,
        receipt: true,
        signUp,
        resend: "failed",
      };
    }
  }

  const check = z
    .object({ botCheck: opaqueCode.optional() })
    .safeParse(formFields(form, ["botCheck"]));
  if (!check.success || (capabilities.bot_check && !check.data.botCheck))
    return {
      ok: false,
      code: "bot_check.failed",
      ...retry,
      ...(intent === "resend_email_link" &&
        previous?.receipt &&
        previous.emailLink && {
          receipt: true,
          emailLink: true,
          resend: "failed",
        }),
    };
  const botCheck = capabilities.bot_check ? check.data.botCheck : undefined;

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
      return { ok: false, code: "unavailable", ...retry };
    const result = await localAuthAction(
      () =>
        host.auth.signIn({
          method: "oidc",
          ...input.data,
          ...(botCheck && { botCheck }),
        }),
      { device: true },
    );
    return result.ok ? result : { ...result, ...retry };
  }
  if (intent === "email_link" || intent === "resend_email_link") {
    if (setup || !methods.email_link || !isReleased("sign_in", released))
      return { ok: false, code: "unavailable", ...retry };
    const input = z
      .object({ email: emailInput })
      .safeParse({ email: formText(form, "email") ?? "" });
    if (!input.success) return { ...validationFailure(input.error), ...retry };
    const result = await localAuthAction(
      () =>
        host.auth.signIn({
          method: "email_link",
          email: input.data.email,
          next: nextPath,
          ...(botCheck && { botCheck }),
        }),
      { device: true, receipt: { ...receipt, signInLink: true } },
    );
    if (!result.ok && (intent === "email_link" || signUp))
      return { ...result, ...retry };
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

  if (intent !== undefined || (previous?.receipt && signUp))
    return { ok: false, code: "unavailable", ...retry };
  if (capabilities.flow_modes.sign_up === "hosted") {
    if (signUp) return { ok: false, code: "unavailable", ...retry };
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
    return { ...validationFailure(formInput.error), ...retry };
  const checked = createAccount.input.safeParse({
    name: formInput.data.name,
    email: formInput.data.email,
    password: formInput.data.password,
    username: formInput.data.username,
    time_zone: formInput.data.timeZone,
    bot_check: botCheck,
    code: setup?.code,
    replaces: signUp,
  });
  if (!checked.success)
    return { ...validationFailure(checked.error), ...retry };
  const input = checked.data;
  const result = await localAuthAction(
    () =>
      host.auth.handOffSignUp(
        {
          name: input.name,
          email: input.email,
          password: input.password,
          username: input.username,
          timeZone: input.time_zone,
          next: nextPath,
          ...(botCheck && { botCheck }),
          ...(input.replaces && { replaces: input.replaces }),
        },
        setup,
      ),
    { device: true, receipt: { ...receipt, requireSignUp: true } },
  );
  return {
    ...result,
    draft,
    receipt: result.ok && result.value.kind === "email_sent",
    signUp: result.ok ? result.signUp : signUp,
  };
}
