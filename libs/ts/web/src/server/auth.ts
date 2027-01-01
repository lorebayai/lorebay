import "server-only";

import { z } from "zod";

import {
  changeAppearance,
  changePassword,
  confirmEmailChange,
  createAccount,
  createSession,
  createRecoveryLink,
  getAppearance,
  getRecoveryLinkState,
  resendConfirmation,
} from "../api/accounts";
import type { Endpoint } from "../api/endpoint";
import { routePath } from "../routes";
import type { WebMessageKey } from "../../messages";
import { webAddress } from "./address";
import { call, newIdempotencyKey, WebApiError, writeProxy } from "./caller";
import { getConfig } from "./config";
import { startDevice } from "./device";
import { safeNext } from "./safe-next";
import {
  clearSessionCookies,
  cookieChange,
  deviceCookie,
  encodeSessionCookies,
  ossSession,
  recoveryCookie,
  type CookieChange,
  type CookieChanges,
  type SessionCookies,
} from "./session-cookie";
import type { SignInLanguages } from "./sign-in-languages";

function languageFields(languages: SignInLanguages | undefined) {
  return {
    ...(languages?.language !== undefined && { language: languages.language }),
    ...(languages?.languageDetected !== undefined && {
      language_detected: languages.languageDetected,
    }),
  };
}

/** Starts password, email link, or OIDC sign-in with a return path. Verify `botCheck`, where present, before anything else. */
export type SignInForm = (
  | {
      method: "password";
      login: string;
      password: string;
      next: string;
      botCheck?: string;
      requestLink?: string;
      languages?: SignInLanguages;
    }
  | { method: "email_link"; email: string; next: string; botCheck?: string }
  | {
      method: "oidc";
      provider: string;
      next: string;
      botCheck?: string;
      /** Forward unchanged to session creation across the OIDC callback. */
      requestLink?: string;
      /** Mapped provider language code for `ui_locales` or the provider's equivalent parameter. */
      uiLocale?: string;
    }
) & {
  /** Forward unchanged to session creation. */
  freshChallenge?: string;
  /** Ask the issuer for interactive reauthentication, using prompt=login and max_age=0 for OIDC. */
  reauthenticate?: boolean;
};

/** Carries the provider's callback and the cookies from the browser that started sign-in. */
export interface OidcCallback {
  code: string;
  state: string;
  cookies: SessionCookies;
  freshChallenge?: string;
  languages?: SignInLanguages;
  error?: string;
  errorDescription?: string;
}

type RunSignUpForm = {
  name: string;
  email: string;
  password: string;
  username: string;
  timeZone: string;
  botCheck?: string;
  /** The `signUp` receipt of the pending sign-up this one replaces. */
  replaces?: string;
  next?: string;
  languages?: SignInLanguages;
};

/** The account details for a sign-up run by this server, or the address alone for one the account store runs. */
export type SignUpForm =
  | RunSignUpForm
  | {
      mode: "hosted";
      email: string;
      next: string;
      botCheck?: string;
      /** The `signUp` receipt of the pending sign-up this one replaces. */
      replaces?: string;
      languages?: SignInLanguages;
    };

/** Sends a confirmation link again, from the sign-up receipt or a refused sign-in. */
export type ResendConfirmation =
  | { from: "sign_up"; email: string; signUp: string }
  | { from: "sign_in"; email: string };

/** Identifies the setup link that starts account creation. */
export interface SetupLinkContext {
  code: string;
}

/** Requests recovery, sets a new password, or confirms an account email link. */
export type RecoveryForm =
  | { step: "request"; email: string; botCheck?: string }
  | { step: "hosted_start"; email: string; botCheck?: string }
  | {
      step: "new_password";
      password: string;
      recoveryReference: string;
      /** The form's idempotency key, repeated only by an unchanged form after an unsure save. */
      key?: string;
    }
  | {
      step: "setup_password";
      code: string;
      password: string;
      languages?: SignInLanguages;
    }
  | {
      step: "confirm_link";
      code: string;
      kind: ConfirmationKind;
      /** These three come with a hosted sign-up's link alone. */
      email?: string;
      name?: string;
      password?: string;
      languages?: SignInLanguages;
    };

/** The purpose the issuer must include as kind on /auth/confirm?code=…&kind=…. */
export type ConfirmationKind =
  "sign_up" | "sign_in" | "recovery" | "email_change";

/** A current authenticator code or a single-use backup code. */
export interface SecondStepCode {
  code: string;
  backup: boolean;
  /** The second step's page passes its return address, for an answer that leads back to that page. */
  next?: string;
}

/** Begins authenticator setup or verifies its first code. */
export type SecondStepSetup = { step: "start" } | { code: string };

/** A refusal to show on the form, with any cookies to write along with it. */
export type AuthRefusal = {
  kind: "refused";
  code: string;
  sentence: string;
  messageKey?: WebMessageKey;
  field?: string;
  suggestion?: string;
  retryAt?: string;
  /** The matched sign-in attempt's return path, when the adapter matched one. */
  next?: string;
  /** Whether the matched sign-in attempt requested forced reauthentication. */
  reauthenticate?: boolean;
  changes?: CookieChanges;
};

/** An account flow's sign-in, next page, or refusal to show on the form. */
export type AuthAnswer =
  | {
      kind: "signed_in";
      changes: CookieChanges;
      next: string;
      /** Set when a post-setup language save failed, so the signed-out cookie stays. */
      keepLanguage?: boolean;
    }
  | ({ kind: "next_page"; address: string; changes?: CookieChanges } & (
      | { page: "second_step" | "username" | "oidc" | "hosted" }
      | { page: "check_email"; signUp?: string }
    ))
  | AuthRefusal;

/** A recovery's answer, which alone may end on the new password page. */
export type RecoveryAnswer =
  | AuthAnswer
  | {
      kind: "email_confirmed";
      otherAddressPending?: boolean;
      changes?: CookieChanges;
    }
  | { kind: "password_saved"; changes?: CookieChanges };

/** What a recovery link does without using it up. `accountId` must match `WebSession.read`'s `userId`. */
export type RecoveryLinkState =
  | { kind: "live"; email: string; accountId?: string }
  | { kind: "ended" }
  | { kind: "not_known" };

/** The account's second step, its remaining backup codes and unmet namespace rules. */
export interface SecondStepState {
  onSince: Date | null;
  waitingForAuthenticator: boolean;
  backupCodesLeft: number;
  /** False when the account store never issues backup codes. */
  backupCodesOffered?: boolean;
  requiredBy: readonly string[];
}

/** Neutral kind of refusal from a second-step setup, code replacement or removal. */
export type SecondStepRefusalKind = "wrong_code" | "too_many_codes" | "other";

/** Setup details, the new state after a change, or a refusal from the account store. */
export type SecondStepAnswer =
  | {
      kind: "set_up";
      secret: string;
      uri: string;
      backupCodesOffered?: boolean;
    }
  | { kind: "done"; backupCodes?: readonly string[]; state: SecondStepState }
  | {
      kind: "refused";
      code: string;
      sentence: string;
      /** May be absent when the account store did not classify the refusal. */
      reason?: SecondStepRefusalKind;
      /** ISO timestamp when a locked account may try again; may be absent. */
      retryAt?: string;
    };

/** Runs or hands off the browser's account flows as discovery directs. */
export interface WebAuth {
  /**
   * Starts sign-in with the chosen method.
   * - For `oidc`, put `uiLocale` (mapped through `languageVendorCodes`) in `ui_locales` or the provider's equivalent parameter, and persist `requestLink` across the OIDC state round-trip (as done for `next`).
   */
  signIn(form: SignInForm): Promise<AuthAnswer>;
  /**
   * Exchanges the authorization code in the browser that started OIDC sign-in.
   * - `code` and `state` are empty strings when absent from the callback.
   * - Match `state` before reading `error`.
   * - Forward `languages` and the persisted `requestLink` (as `request_link`) to `create_session` when opening a session.
   * - Answer `sign_in.not_finished` when both or neither of `code` and `error` are present, or when `error` is unknown.
   * - `errorDescription` is the provider's text; read it only to pick a code and never put it in a refusal's sentence.
   */
  exchangeOidcCode(callback: OidcCallback): Promise<AuthAnswer>;
  /**
   * Runs sign-up, with any setup link. `check_email` always carries `signUp`, a later one's `replaces`, and is the same for every address.
   *
   * For a hosted sign-up:
   * - The mailed link is `/auth/confirm?code=…&kind=sign_up&email=…`, percent-encoded (`+` is `%2B`).
   * - The code is long, random, single-use and expires.
   * - Any setup link and `next` stay in the signing-up browser alone, never on the pending sign-up or in the link.
   * - A kept setup link is kept with its address, used only when the verified address is that one, and dropped at the next sign-up, Confirm or sign-out.
   */
  handOffSignUp(
    form: SignUpForm,
    setupLink?: SetupLinkContext,
  ): Promise<AuthAnswer>;
  /**
   * Sends the confirmation link again. `email` is unverified: match it to the receipt or to the sign-in proof in `cookies`, and pace it.
   * It answers the same for every address, pacing refusals included.
   * An adapter bounds each call it makes in time; `ossAuth` uses `WEB__API__TIMEOUT` (default 10 seconds).
   */
  resendConfirmation(
    form: ResendConfirmation,
    cookies: SessionCookies,
  ): Promise<{ kind: "sent"; changes?: CookieChanges } | AuthRefusal>;
  /**
   * Handles recovery and account email links, supplied with their exact purpose.
   *
   * Where recovery is `hosted`:
   * - `hosted_start` mails `/auth/confirm?code=…&kind=recovery` and answers `check_email` at `/forgot-password`, in the same words, time and limits for every address.
   * - `hosted_start` checks `botCheck` before anything else.
   * - `hosted_start` counts each try before it looks the account up.
   * - A recovery `confirm_link` answers `signed_in` with `next` at the new password page, and keeps the reference for `readRecoveryReference`.
   * - A recovery `confirm_link` accepts only a recovery's code.
   * - A recovery `confirm_link` calls `create_session` with the link's own end as `recovery_expires_at` before any other request carries its token, and nothing extends that end.
   * - The reference stays in an `HttpOnly` cookie named `recoveryCookie`, and out of addresses, logs, errors and HTML.
   * - `new_password` may follow `confirm_link` in the same request, with the cookies that answered it.
   * - `new_password` forwards `key` as the write's idempotency key.
   * - `new_password` answers `password_saved`; its `session.fresh_sign_in_required` and `session.provider_sign_in_required` refusals offer a new link.
   * - `new_password` refuses as `unavailable` where the password may yet be saved.
   *
   * For a hosted sign-up's `confirm_link`:
   * - A link without `email`, `name` and `password`, or breaking the adapter's own rules (`validation.failed` on `name` or `password`), is refused before it is used.
   * - The code is verified as a sign-up's, never a recovery's, and the verified address is compared with `email`, ignoring case, before anything is saved.
   * - A mismatch, a finished account, or an expired, used, replaced or unknown link answers `sign_in.failed` alike, without looking the address up first.
   * - Nothing set for the address before Confirm stays valid after it, also when saving the new password fails.
   * - A refusal ends any session the check opened, and neither writes nor clears a session cookie.
   * - With no answer from its platform, the adapter asks once more.
   * - Where the link may then be used, it never throws: it answers `signed_in`, or a refusal that is true either way, such as `sign_up.password_unsaved`.
   * - It throws only while the link is surely unused, and passes on a refused account without `field`.
   * - A platform that refuses the password after the link is used answers `sign_up.password_unsaved`; `unavailable` and `link.invalid` belong to the page.
   * - `sign_up.password_unsaved` follows an unanswered link check only if the reset link also reaches a never-confirmed address, else `sign_in.failed`.
   * - A session still held after such a failure answers `signed_in` to the new password page, where the web serves it.
   * - A refusal sentence never names a button and never says the address is confirmed.
   * - Every refusal other than `sign_up.password_unsaved` says why and what the person can do.
   * - `code`, `email`, `name` and `password` stay out of logs and errors, and the code and address out of access logs on `/auth/confirm` and `/sign-in`.
   *
   * For a hosted email change's `confirm_link`:
   * - It answers `email_confirmed`, with `otherAddressPending` while the other address's link is still to be opened.
   * - It signs nobody in, and neither writes nor clears the browser's session cookies.
   * - An expired or used link answers `sign_in.failed`.
   * - Once a confirmation may have been applied, it never throws.
   */
  recover(form: RecoveryForm): Promise<RecoveryAnswer>;
  /** Gives the reference a confirmed recovery link left in this session, or null without one. */
  readRecoveryReference(cookies: SessionCookies): Promise<string | null>;
  /**
   * Reads what a recovery link does without consuming it.
   * Optional: a host without this method leaves the page as today (`not_known`).
   * `accountId` must be the exact `userId` returned by `WebSession.read`.
   * Adapters supporting a second step or running without the `profile` surface must include `accountId`.
   * Never log `code` or `email`, and keep both out of URLs and error messages.
   */
  readRecoveryLink?(code: string): Promise<RecoveryLinkState>;
  /**
   * Records a pass the account store holds, and says what the second step's page draws: `next` when no code is
   * needed, `setup` when the session may set up the authenticator, else `code`. It never refuses with
   * `session.second_step_required`.
   */
  resumeSecondStep(): Promise<"next" | "code" | "setup">;
  /** Verifies the second step for the signed-in session. */
  verifySecondStep(code: SecondStepCode): Promise<AuthAnswer>;
  /** Gives the account's current second-step state. */
  readSecondStep(): Promise<SecondStepState>;
  /** Sets up an authenticator and issues backup codes once it is verified. */
  setUpSecondStep(step: SecondStepSetup): Promise<SecondStepAnswer>;
  /** Uses a current code to replace all unused backup codes. */
  newBackupCodes(code: SecondStepCode): Promise<SecondStepAnswer>;
  /** Uses a current code to turn the second step off. */
  turnOffSecondStep(code: SecondStepCode): Promise<SecondStepAnswer>;
  /** Requests session termination and supplies cookie clears even if the request fails. */
  signOut(cookies: SessionCookies): Promise<CookieChanges>;
}

export const unsupportedRefusal = {
  kind: "refused",
  code: "server.feature_unsupported",
  sentence: "This Lorebay server doesn't support this.",
  messageKey: "web.account.refusal.serverUnsupported",
} as const;

const unsupportedSecondStepRefusal = {
  ...unsupportedRefusal,
  reason: "other",
} as const;

const refuseUnsupported = () => Promise.resolve(unsupportedRefusal);
const refuseUnsupportedSecondStep = () =>
  Promise.resolve(unsupportedSecondStepRefusal);
const rejectUnsupported = () => {
  // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- Auth methods with a success-only return type reject with the refusal object.
  return Promise.reject(unsupportedRefusal);
};

const endSession = {
  method: "DELETE",
  path: "/v1/sign-in",
  input: z.object({}),
  answer: z.object({ outcome: z.literal("done") }),
  surface: "sign_in",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

function passwordRefusal(error: unknown): AuthRefusal {
  if (!(error instanceof WebApiError) || error.kind !== "problem") throw error;
  const rule = error.fieldErrors?.find(({ field }) => field === "password");
  // A server failure can follow the save; a capability it doesn't offer cannot.
  const unsure =
    error.status >= 500 && error.code !== "server.feature_unsupported";
  const detail = rule?.detail ?? error.detail;
  return {
    kind: "refused",
    code: unsure ? "unavailable" : error.code,
    sentence: detail ?? "Your password wasn't saved.",
    ...(detail === undefined && {
      messageKey: "web.account.refusal.passwordNotSaved" as const,
    }),
    field: rule || error.code === "password.unchanged" ? "password" : undefined,
  };
}

function recoveryRefusal(error: unknown): AuthRefusal {
  if (!(error instanceof WebApiError) || error.kind !== "problem") throw error;
  return {
    kind: "refused",
    code: error.code,
    sentence: error.detail ?? "Try again in a minute.",
    ...(error.detail === undefined && {
      messageKey: "web.account.validation.retry" as const,
    }),
    retryAt: error.retryAt,
  };
}

/** Saves the cookie language after a setup flow opens a session; returns true to keep the cookie on failure. */
async function adoptSetupLanguage(
  accessToken: string | undefined,
  languages: SignInLanguages | undefined,
): Promise<boolean> {
  if (!languages?.language || !accessToken) return false;
  try {
    const appearance = await call(getAppearance, {}, { token: accessToken });
    if (appearance.language !== null) return false;
    await call(
      changeAppearance,
      { language: languages.language },
      { token: accessToken, idempotencyKey: newIdempotencyKey() },
    );
    return false;
  } catch {
    return true;
  }
}

/** Sets the password of the account a setup link names, which also signs this browser in. */
async function setUpPassword({
  code,
  password,
  languages,
}: Extract<RecoveryForm, { step: "setup_password" }>) {
  const { result, change } = await startDevice(async () => {
    try {
      return await call(
        changePassword,
        { password, code },
        {
          token: null,
          idempotencyKey: newIdempotencyKey(),
          timeoutMs: getConfig().api.passwordTimeoutMs,
        },
      );
    } catch (error) {
      return passwordRefusal(error);
    }
  });
  if ("kind" in result) return result;
  const keepLanguage = await adoptSetupLanguage(
    result.session?.access_token,
    languages,
  );
  return signedIn(result.session ?? {}, change, undefined, keepLanguage);
}

/** Auth adapter for self-hosted `lorebayd` deployments. */
export const ossAuth: WebAuth = {
  async signIn(form) {
    if (form.method !== "password") return unsupportedRefusal;

    const { result, change } = await startDevice(async () => {
      try {
        return await call(
          createSession,
          {
            method: "password",
            login: form.login,
            password: form.password,
            fresh_challenge: form.freshChallenge,
            ...(form.botCheck ? { bot_check: form.botCheck } : {}),
            ...(form.requestLink ? { request_link: form.requestLink } : {}),
            ...languageFields(form.languages),
          },
          { token: null, idempotencyKey: newIdempotencyKey() },
        );
      } catch (error) {
        if (error instanceof WebApiError && error.kind === "problem") {
          return {
            kind: "refused" as const,
            code: error.code,
            sentence: error.detail ?? "Sign-in failed.",
            ...(error.detail === undefined && {
              messageKey: "web.account.refusal.signInFailed" as const,
            }),
            suggestion: error.suggestion,
            retryAt: error.retryAt,
          };
        }
        throw error;
      }
    });

    if ("kind" in result) return result;
    return signedIn(result, change, form.next);
  },
  exchangeOidcCode: refuseUnsupported,
  async handOffSignUp(form, setup) {
    if ("mode" in form) return unsupportedRefusal;
    try {
      const { result, change } = await startDevice(() =>
        call(
          createAccount,
          {
            name: form.name,
            email: form.email,
            username: form.username,
            password: form.password,
            time_zone: form.timeZone,
            bot_check: form.botCheck,
            code: setup?.code,
            replaces: form.replaces,
          },
          { token: null, idempotencyKey: newIdempotencyKey() },
        ),
      );
      if (result.email_confirmation === "link_sent" && !result.session) {
        const address = webAddress(
          getConfig().bases,
          routePath(setup ? "setup_link" : "sign_up"),
        );
        if (setup) address.searchParams.set("code", setup.code);
        return {
          kind: "next_page",
          page: "check_email",
          address: address.href,
          signUp: result.sign_up,
        };
      }
      const keepLanguage = await adoptSetupLanguage(
        result.access_token,
        form.languages,
      );
      return signedIn(result, change, form.next, keepLanguage);
    } catch (error) {
      if (!(error instanceof WebApiError) || error.kind !== "problem")
        throw error;
      const field = error.fieldErrors?.[0];
      const detail = field?.detail ?? error.detail;
      return {
        kind: "refused",
        code: error.code,
        sentence: detail ?? "Sign-up failed.",
        ...(detail === undefined && {
          messageKey: "web.account.refusal.signUpFailed" as const,
        }),
        field: field?.field ?? (error.suggestion ? "username" : undefined),
        suggestion: error.suggestion,
        retryAt: error.retryAt,
      };
    }
  },
  async resendConfirmation({ email }) {
    try {
      await call(
        resendConfirmation,
        { email },
        { idempotencyKey: newIdempotencyKey() },
      );
      return { kind: "sent" };
    } catch (error) {
      if (!(error instanceof WebApiError) || error.kind !== "problem")
        throw error;
      return {
        kind: "refused",
        code: error.code,
        sentence: error.detail ?? "Try again in a minute.",
        ...(error.detail === undefined && {
          messageKey: "web.account.validation.retry" as const,
        }),
        suggestion: error.suggestion,
        retryAt: error.retryAt,
      };
    }
  },
  async recover(form) {
    if (form.step === "setup_password") return setUpPassword(form);
    if (form.step === "request") {
      try {
        await call(
          createRecoveryLink,
          { email: form.email, bot_check: form.botCheck },
          { token: null, idempotencyKey: newIdempotencyKey() },
        );
        return {
          kind: "next_page",
          page: "check_email",
          address: webAddress(getConfig().bases, routePath("forgot_password"))
            .href,
        };
      } catch (error) {
        return recoveryRefusal(error);
      }
    }
    if (form.step === "confirm_link" && form.kind === "email_change") {
      try {
        await call(
          confirmEmailChange,
          { code: form.code },
          { token: null, idempotencyKey: newIdempotencyKey() },
        );
        return { kind: "email_confirmed" };
      } catch (error) {
        return recoveryRefusal(error);
      }
    }
    if (form.step === "confirm_link" && form.kind === "sign_up") {
      try {
        const { result, change } = await startDevice(() =>
          call(
            createSession,
            {
              method: "email_link",
              code: form.code,
              ...languageFields(form.languages),
            },
            { token: null, idempotencyKey: newIdempotencyKey() },
          ),
        );
        return signedIn(result, change, undefined);
      } catch (error) {
        return recoveryRefusal(error);
      }
    }
    if (form.step === "confirm_link" && form.kind === "recovery") {
      try {
        const { result, change } = await startDevice(() =>
          call(
            createSession,
            {
              method: "recovery",
              code: form.code,
              ...languageFields(form.languages),
            },
            { token: null, idempotencyKey: newIdempotencyKey() },
          ),
        );
        const expiresAt = Date.parse(result.recovery_expires_at ?? "");
        if (!result.recovery_reference || !Number.isFinite(expiresAt))
          throw new WebApiError(500, "server.invalid_answer", "invalid_answer");
        const answer = signedIn(result, change, routePath("new_password"));
        if (answer.kind !== "signed_in") return answer;
        return {
          ...answer,
          changes: {
            ...answer.changes,
            cookies: [
              ...answer.changes.cookies,
              cookieChange(
                recoveryCookie,
                result.recovery_reference,
                Math.max(0, Math.floor((expiresAt - Date.now()) / 1000)),
              ),
            ],
          },
        };
      } catch (error) {
        return recoveryRefusal(error);
      }
    }
    if (form.step !== "new_password") return unsupportedRefusal;
    try {
      await call(
        changePassword,
        { password: form.password, recovery_reference: form.recoveryReference },
        {
          idempotencyKey: form.key ?? newIdempotencyKey(),
          timeoutMs: getConfig().api.passwordTimeoutMs,
        },
      );
    } catch (error) {
      return passwordRefusal(error);
    }
    return {
      kind: "password_saved",
      changes: { cookies: [cookieChange(recoveryCookie, "", 0)], headers: {} },
    };
  },
  readRecoveryReference: (cookies) =>
    Promise.resolve(cookies[recoveryCookie]?.trim() || null),
  async readRecoveryLink(code) {
    try {
      const answer = await call(
        getRecoveryLinkState,
        { code },
        { token: null },
      );
      return answer.state === "live"
        ? { kind: "live", email: answer.email, accountId: answer.account_id }
        : { kind: "ended" };
    } catch {
      return { kind: "not_known" };
    }
  },
  resumeSecondStep: rejectUnsupported,
  verifySecondStep: refuseUnsupported,
  readSecondStep: rejectUnsupported,
  setUpSecondStep: refuseUnsupportedSecondStep,
  newBackupCodes: refuseUnsupportedSecondStep,
  turnOffSecondStep: refuseUnsupportedSecondStep,
  async signOut(cookies) {
    const session = await ossSession.read(cookies);
    if (session.kind === "signed_in") {
      await writeProxy(
        endSession,
        {},
        { headers: new Headers(), device: cookies[deviceCookie] },
        session.accessToken,
      ).catch(() => undefined);
    }
    return { cookies: clearSessionCookies(cookies), headers: {} };
  },
};

function signedIn(
  result: Pick<
    z.output<typeof createSession.answer>,
    "access_token" | "refresh_token" | "expires_at"
  >,
  change: CookieChange | null,
  next: string | undefined,
  keepLanguage = false,
): AuthAnswer {
  const expiresAt =
    result.expires_at === undefined
      ? Number.NaN
      : Date.parse(result.expires_at);
  if (
    !result.access_token ||
    !result.refresh_token ||
    !Number.isFinite(expiresAt)
  )
    throw new WebApiError(500, "server.invalid_answer", "invalid_answer");
  const sessionCookies = encodeSessionCookies({
    accessToken: result.access_token,
    refreshToken: result.refresh_token,
    expiresAt,
  });
  if (!sessionCookies)
    throw new WebApiError(500, "server.invalid_answer", "invalid_answer");
  return {
    kind: "signed_in",
    changes: {
      cookies: change ? [...sessionCookies, change] : sessionCookies,
      headers: {},
    },
    next: safeNext(next, getConfig().bases.web),
    ...(keepLanguage && { keepLanguage: true }),
  };
}
