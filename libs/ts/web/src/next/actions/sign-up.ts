"use server";

import { host } from "@host";
import { z } from "zod";

import { createAccount, startOidc } from "../../api/accounts";
import {
  isReleased,
  releasedSurfaces,
  signUpOffered,
} from "../../capabilities";
import {
  unsupportedRefusal,
  type SetupLinkContext,
  type SignUpForm,
} from "../../server/auth";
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
  resendConfirmationEmail,
  returnPath,
  validationFailure,
  type AuthFlow,
  type AuthState,
} from "../auth/auth-action";
import { emailSignUpOffered } from "../auth/account-entry";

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

const timeZone = z
  .string()
  .trim()
  .refine((value) => {
    try {
      new Intl.DateTimeFormat("en", { timeZone: value });
      return Boolean(value);
    } catch {
      return false;
    }
  }, "Enter a time zone like Europe/Berlin or UTC.");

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
  timeZone,
});

/** The account store's password rule is its own: no normalizing, trimming or maximum. */
function hostedIdentity(rule: typeof host.passwordRule) {
  const password = z.string().min(1, "Enter your password.");
  return signUpInput.extend({
    name: signUpInput.shape.name.refine(
      (value) => Array.from(value).length <= 100,
      "A name has 1 to 100 characters.",
    ),
    password: rule
      ? password.refine(
          (value) => Array.from(value).length >= rule.minLength,
          rule.sentence,
        )
      : password,
    timeZone,
  });
}

type Details = Record<
  "name" | "email" | "username" | "timeZone" | "password",
  string
>;

/** Checks what the person typed and builds the adapter's form for the flow's mode. */
function readSignUpForm(
  hosted: boolean,
  details: Details,
  {
    setup,
    ...context
  }: {
    next: string;
    botCheck?: string;
    replaces?: string;
    setup?: SetupLinkContext;
  },
): { success: true; form: SignUpForm } | { success: false; error: z.ZodError } {
  const optional = {
    ...(context.botCheck && { botCheck: context.botCheck }),
    ...(context.replaces && { replaces: context.replaces }),
  };
  if (hosted) {
    const input = hostedIdentity(host.passwordRule).safeParse(details);
    if (!input.success) return input;
    return {
      success: true,
      form: {
        mode: "hosted",
        ...input.data,
        next: context.next,
        ...optional,
      },
    };
  }
  const input = identity.safeParse(details);
  if (!input.success) return input;
  const checked = createAccount.input.safeParse({
    name: input.data.name,
    email: input.data.email,
    password: input.data.password,
    username: input.data.username,
    time_zone: input.data.timeZone,
    bot_check: context.botCheck,
    code: setup?.code,
    replaces: context.replaces,
  });
  if (!checked.success) return checked;
  const { name, email, password, username, time_zone } = checked.data;
  return {
    success: true,
    form: {
      name,
      email,
      password,
      username,
      timeZone: time_zone,
      next: context.next,
      ...optional,
    },
  };
}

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
    const input = emailInput.safeParse(draft.email);
    if (!signUp) return { ok: false, code: "validation.failed", ...retry };
    const result = input.success
      ? await resendConfirmationEmail({
          from: "sign_up",
          email: input.data,
          signUp,
        })
      : ({ ok: false, code: "validation.failed" } as const);
    return {
      ...result,
      draft: previous?.draft ?? draft,
      receipt: true,
      signUp,
      resend: result.ok ? "sent" : "failed",
    };
  }

  if (
    (intent === undefined || intent === "email_link") &&
    !emailSignUpOffered(discovery)
  )
    return {
      ok: false,
      code: "unavailable",
      detail: unsupportedRefusal.sentence,
      ...retry,
    };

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
  const hosted = capabilities.flow_modes.sign_up === "hosted";
  const read = readSignUpForm(
    hosted,
    {
      name: draft.name ?? "",
      email: draft.email ?? "",
      username: draft.username ?? "",
      timeZone: draft.timeZone ?? "",
      password: formText(form, "password") ?? "",
    },
    { next: nextPath, botCheck, replaces: signUp, setup },
  );
  if (!read.success) return { ...validationFailure(read.error), ...retry };
  const result = await localAuthAction(
    () => host.auth.handOffSignUp(read.form, setup),
    { device: true, receipt: { ...receipt, requireSignUp: true } },
  );
  const refusedFields = Object.keys(result.fields ?? {});
  const drawn = ["name", "email", "password", "timeZone"];
  if (!hosted) drawn.push("username");
  // The store no longer knows this pending sign-up, so the next one starts afresh.
  const forgotten = refusedFields.includes("replaces");
  return {
    ...result,
    // A field the form doesn't draw leaves its sentence to the notice.
    fields: refusedFields.some((field) => drawn.includes(field))
      ? result.fields
      : undefined,
    draft,
    receipt: result.ok && result.value.kind === "email_sent",
    signUp: result.ok ? result.signUp : forgotten ? undefined : signUp,
  };
}
