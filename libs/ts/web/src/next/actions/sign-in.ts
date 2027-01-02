"use server";

import { host } from "@host";
import { cookies } from "next/headers";
import { getLocale } from "next-intl/server";
import { z } from "zod";

import { startOidc } from "../../api/accounts";
import { isReleased, releasedSurfaces } from "../../capabilities";
import { languageVendorCodes } from "../../language-options";
import { matchRoute, relativeWebPath } from "../../routes";
import { readAccountDiscovery } from "../../server/discovery";
import {
  freshReturnCookie,
  takeFreshChallenge,
} from "../../server/fresh-challenge";
import { getReadingViewer } from "../../server/gate";
import { signInLanguages } from "../../server/sign-in-languages";
import {
  emailInput,
  signInInput,
} from "../../views/account/accounts/sign-up/account-validation";
import { emailSignInOnly } from "../auth/account-entry";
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

type Draft = {
  login?: string;
  resendFrom?: "receipt" | "sign_in";
  emailLink?: boolean;
};
export type SignInResult = AuthState<AuthFlow, Draft>;

const requestLinkTokenPattern = /^[0-9a-hjkmnp-tv-z]{8}$/u;

function requestLinkToken(
  nextPath: string,
  surfaces: ReadonlySet<string>,
): string | undefined {
  if (!isReleased("step_up", surfaces) || !isReleased("short_links", surfaces))
    return undefined;
  let pathname: string;
  try {
    pathname = relativeWebPath(
      host.bases.web,
      new URL(nextPath, host.bases.web).pathname,
    );
  } catch {
    return undefined;
  }
  const match = matchRoute(pathname);
  if (
    match?.id !== "request_link" &&
    !(
      match?.id === "goal_link" && !isReleased("achievement_requests", surfaces)
    )
  )
    return undefined;
  const token = match.params.token;
  return token && requestLinkTokenPattern.test(token) ? token : undefined;
}

export async function signInAction(
  next: string | undefined,
  fresh: boolean,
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
  const store = await cookies();
  // The second-step page's way back sends `fresh` too, on a sign-in that reads nothing yet.
  const viewer = fresh && next !== undefined ? await getReadingViewer() : null;
  // Every attempt writes it, so an ordinary one forgets an abandoned step.
  store.set(
    freshReturnCookie(
      viewer ? { viewerId: viewer.userId, next: nextPath } : undefined,
    ),
  );
  const snapshot = Object.fromEntries(
    store.getAll().map(({ name, value }) => [name, value]),
  );
  const freshChallenge = takeFreshChallenge(snapshot);
  const reauthenticate = fresh || freshChallenge !== undefined;
  const surfaces = releasedSurfaces(discovery);
  const requestLink = requestLinkToken(nextPath, surfaces);

  if (intent === "oidc") {
    const input = startOidc.input.safeParse({
      provider: formText(form, "provider"),
      next: nextPath,
    });
    if (
      !input.success ||
      !isReleased("social_sign_in", surfaces) ||
      !methods.oidc.some(({ id }) => id === input.data.provider)
    )
      return { ok: false, code: "unavailable", draft };
    const uiLocale = languageVendorCodes[await getLocale()]?.identity;
    return localAuthAction(
      () =>
        host.auth.signIn({
          method: "oidc",
          ...input.data,
          freshChallenge,
          reauthenticate,
          ...(requestLink ? { requestLink } : {}),
          ...(uiLocale !== undefined && { uiLocale }),
        }),
      { device: true },
    );
  }

  if (intent === "resend") {
    const email = emailInput.safeParse(formText(form, "email"));
    if (!email.success) return { ok: false, code: "validation.failed", draft };
    draft.login = email.data;
    const result = await resendConfirmationEmail({
      from: "sign_in",
      email: email.data,
    });
    return { ...result, draft };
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
          reauthenticate,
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
  const input = (
    emailSignInOnly(discovery)
      ? signInInput.extend({ login: emailInput })
      : signInInput
  ).safeParse({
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
  const languages = await signInLanguages();
  const result = await localAuthAction(
    () =>
      host.auth.signIn({
        method: "password",
        ...input.data,
        next: nextPath,
        freshChallenge,
        reauthenticate,
        ...(discovery.capabilities.bot_check &&
          check.data.botCheck && { botCheck: check.data.botCheck }),
        ...(requestLink ? { requestLink } : {}),
        ...(languages && { languages }),
      }),
    { device: true, receipt: { route: "sign_in", next } },
  );
  return { ...result, draft };
}
