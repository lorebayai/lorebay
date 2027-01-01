import "server-only";

import { host } from "@host";
import { cookies } from "next/headers";
import { redirect, RedirectType } from "next/navigation";
import { z } from "zod";

import { getProfile } from "../../api/accounts";
import { isReleased } from "../../capabilities";
import { sessionRevisionCookie } from "../../live/session-revision";
import { routePath, type RouteId } from "../../routes";
import {
  requestAddress,
  returnAddress as webReturnAddress,
  webAddress,
} from "../../server/address";
import type {
  AuthAnswer,
  RecoveryAnswer,
  ResendConfirmation,
} from "../../server/auth";
import { call, WebApiError } from "../../server/caller";
import { startDevice } from "../../server/device";
import { readReleasedSurfaces } from "../../server/discovery";
import {
  clearFreshChallenge,
  isFreshReturn,
  readPasswordResume,
} from "../../server/fresh-challenge";
import { gate, withEndedNotice } from "../../server/gate";
import { forgetRecovery } from "../../server/held-recovery";
import { languageCookie } from "../../server/locale";
import { safeNext } from "../../server/safe-next";
import {
  cookieChange,
  cookieMaxAge,
  isSessionCookie,
  recoveryCookie,
  type CookieChange,
  type CookieChanges,
  type SessionCookies,
} from "../../server/session-cookie";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
} from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import {
  fieldRefusal,
  type FieldRefusal,
} from "../../views/account/accounts/sign-up/account-validation";

export const nonempty = z.string().trim().min(1);
export const opaqueCode = z
  .string()
  .min(1)
  .refine((value) => value.trim() !== "");
export const confirmationKind = z.enum([
  "sign_up",
  "sign_in",
  "recovery",
  "email_change",
]);

export type AuthState<
  Value = undefined,
  Draft = undefined,
> = ActionResult<Value> & {
  draft?: Draft;
  fields?: Readonly<Record<string, FieldRefusal>>;
  suggestion?: string;
  retryAt?: string;
};

export type AuthForm<Value = undefined, Draft = undefined> = (
  previous: AuthState<Value, Draft> | null,
  form: FormData,
) => Promise<AuthState<Value, Draft>>;

export type AuthFlow =
  | { kind: "document"; href: string }
  | { kind: "email_confirmed"; otherAddressPending?: boolean }
  | { kind: "email_sent" }
  | { kind: "password_saved"; continueHref: string };

export function isExportDownloadAddress(target: URL): boolean {
  return target.pathname.startsWith(
    webAddress(host.bases, "/web/exports/").pathname,
  );
}

export function isDownloadAddress(target: URL): boolean {
  return (
    isExportDownloadAddress(target) ||
    target.pathname.startsWith(
      webAddress(host.bases, "/web/downloads/").pathname,
    )
  );
}

export function afterAuthAddress(target: URL): URL {
  if (!isDownloadAddress(target)) return target;
  const address = webAddress(host.bases, routePath("sign_in_download"));
  address.searchParams.set("next", returnPath(target.pathname + target.search));
  return address;
}

export function formText(form: FormData, name: string) {
  const values = form.getAll(name);
  return values.length === 1 && typeof values[0] === "string"
    ? values[0]
    : undefined;
}

export function formFields(form: FormData, names: readonly string[]) {
  return Object.fromEntries(names.map((name) => [name, formText(form, name)]));
}

export function validationFailure(error: z.ZodError): AuthState<never, never> {
  const fields: Record<string, FieldRefusal> = {};
  for (const issue of error.issues) {
    const name = issue.path[0];
    if (typeof name === "string") {
      const isRule = issue.code === "custom" && issue.params?.isRule === true;
      fields[name === "time_zone" ? "timeZone" : name] ??= fieldRefusal(
        issue.message,
        isRule,
      );
    }
  }
  return { ok: false, code: "validation.failed", fields };
}

export function refused(error: unknown): AuthState<never, never> {
  if (error instanceof WebApiError && error.kind === "problem")
    return {
      ok: false,
      code: error.code,
      detail: error.detail,
      suggestion: error.suggestion,
      retryAt: error.retryAt,
    };
  return { ok: false, code: "unavailable" };
}

export function returnPath(value: unknown): string {
  return safeNext(value, host.bases.web);
}

export function returnAddress(value: unknown): URL {
  return webReturnAddress(host.bases, value);
}

export function localAuthDestination(
  answer: Extract<AuthAnswer, { kind: "next_page" }>,
): URL {
  // A next page's address may be absolute, which is followed on the web's own origin only.
  const base = new URL(host.bases.web);
  const target = URL.parse(answer.address, base);
  return returnAddress(
    target?.origin === base.origin
      ? target.pathname + target.search + target.hash
      : "/",
  );
}

export function redirectAfterAuth(value: unknown): never {
  redirect(afterAuthAddress(returnAddress(value)).href, RedirectType.replace);
}

/** The username page, which goes on to `next` once the username is confirmed. */
export function usernameAddress(next: unknown): URL {
  const address = webAddress(host.bases, routePath("sign_in_username"));
  address.searchParams.set("next", returnPath(next));
  return address;
}

/**
 * Where a finished sign-in goes: `next`, behind the username page for an unconfirmed account unless fresh.
 * `written` holds the sign-in's cookie changes where the request's cookie store lacks them.
 */
export async function signedInAddress(
  next: unknown,
  written: readonly Pick<CookieChange, "name" | "value">[] = [],
): Promise<URL> {
  const target = returnAddress(next);
  // The second-step page can send the username page's own address round again.
  if (target.pathname === usernameAddress(next).pathname) return target;
  // A reset sets its password first; saving it then asks for a missing username.
  const reset = webAddress(host.bases, routePath("new_password"));
  if (target.pathname === reset.pathname) return target;
  const heldCookies = await readCookies();
  const held = new Map(Object.entries(heldCookies));
  for (const { name, value } of written) held.set(name, value);
  const session = await host.session.read(
    Object.fromEntries([...held].filter(([, value]) => value !== "")),
  );
  if (session.kind !== "signed_in") return target;
  const resumeKey = target.searchParams.get("resume");
  const passwordResume = resumeKey
    ? readPasswordResume(heldCookies, resumeKey)
    : undefined;
  if (
    passwordResume &&
    passwordResume.viewerId !== session.userId &&
    target.pathname ===
      webAddress(host.bases, routePath("settings_security")).pathname
  ) {
    target.searchParams.delete("resume");
  }
  // The step comes first; the next ordinary sign-in asks for the username.
  if (isFreshReturn(heldCookies, session.userId, returnPath(next))) {
    return afterAuthAddress(target);
  }
  const cleanedNext = `${target.pathname}${target.search}${target.hash}`;
  try {
    const profile = await call(getProfile, {}, { token: session.accessToken });
    if (profile.username_confirmed) return afterAuthAddress(target);
  } catch (error) {
    // An unreadable profile must not stop a sign-in.
    if (error instanceof WebApiError) return afterAuthAddress(target);
    throw error;
  }
  return usernameAddress(cleanedNext);
}

export function signInAddress(next?: string): URL {
  const address = webAddress(host.bases, routePath("sign_in"));
  if (next !== undefined) address.searchParams.set("next", returnPath(next));
  return address;
}

export function documentAddress(
  value: string,
  oauth = false,
): string | undefined {
  if (value !== value.trim() || /\p{Cc}/u.test(value)) return undefined;
  const target = URL.parse(value);
  if (!target || target.username || target.password) return undefined;
  if (target.protocol === "https:" || target.protocol === "http:") return value;

  // Registered native OAuth clients may return through their own URI schemes.
  if (
    oauth &&
    !["javascript:", "data:", "vbscript:", "blob:", "file:", "about:"].includes(
      target.protocol,
    )
  )
    return value;
  return undefined;
}

export async function authAccess(id: RouteId, signedIn = false) {
  const access = await gate(id);
  if (access.kind === "notice") return false;
  // `gate` answers no viewer for a refused sign-in, which the cookie still holds.
  if (signedIn && !access.viewer) {
    const signIn = signInAddress(await requestAddress());
    redirect((await withEndedNotice(signIn)).href);
  }
  return true;
}

export async function readAuthPreamble<T>(read: () => Promise<T>) {
  try {
    return await read();
  } catch (error) {
    if (error instanceof AccountStoreUnreachable) return;
    if (error instanceof WebApiError) {
      if (error.kind === "problem")
        endSessionOnRefusal(error, await requestAddress());
      return;
    }
    throw error;
  }
}

type EmailReceipt = {
  route: "sign_in" | "sign_up" | "setup_link" | "forgot_password";
  next?: string;
  setupCode?: string;
  signInLink?: boolean;
  requireSignUp?: boolean;
};

function matchesRouteAddress(address: URL, route: RouteId): boolean {
  const path = routePath(route);
  return (
    address.pathname === path ||
    address.pathname === webAddress(host.bases, path).pathname
  );
}

function matchesEmailReceipt(
  destination: URL,
  incoming: string,
  receipt: EmailReceipt,
): boolean {
  const current = new URL(incoming, host.bases.web);
  const address = webAddress(host.bases, routePath(receipt.route));
  const canonicalSignIn = receipt.route === "sign_up" && receipt.signInLink;
  if (
    current.pathname !== address.pathname ||
    destination.hash ||
    (!matchesRouteAddress(destination, receipt.route) &&
      !(canonicalSignIn && matchesRouteAddress(destination, "sign_in")))
  )
    return false;

  for (const name of new Set(destination.searchParams.keys())) {
    const values = destination.searchParams.getAll(name);
    if (name === "code" && receipt.route === "setup_link") {
      if (values.length !== 1 || values[0] !== receipt.setupCode) return false;
    } else if (name === "next") {
      const explicit = values[0];
      if (
        values.length !== 1 ||
        explicit === undefined ||
        explicit !== returnPath(explicit) ||
        returnAddress(explicit).href !== returnAddress(receipt.next).href
      )
        return false;
    } else {
      const existing = current.searchParams.getAll(name);
      if (
        existing.length !== values.length ||
        values.some((value, index) => existing[index] !== value)
      )
        return false;
    }
  }
  return true;
}

export async function endReplacedSession(
  snapshot: SessionCookies,
): Promise<CookieChanges> {
  let ended: CookieChanges;
  try {
    ended = await host.auth.signOut(snapshot);
  } catch {
    // The new session already exists even if the old one could not be ended.
    ended = host.session.clear(snapshot);
  }
  // The old session's recovery and any held link go with it; a new link's cookies are written over this.
  return {
    ...ended,
    cookies: [
      ...ended.cookies,
      cookieChange(recoveryCookie, "", 0),
      ...forgetRecovery(snapshot),
    ],
  };
}

export function mergeCookieChanges(
  replaced: CookieChanges | undefined,
  next: CookieChanges | undefined,
  device: CookieChange | null,
) {
  const merged = new Map<string, CookieChange>();
  for (const cookie of replaced?.cookies ?? []) merged.set(cookie.name, cookie);
  for (const cookie of next?.cookies ?? []) merged.set(cookie.name, cookie);
  if (device) merged.set(device.name, device);
  const cookies = Array.from(merged.values());
  if (!replaced) return cookies;
  return [
    {
      ...cookieChange(sessionRevisionCookie, crypto.randomUUID(), cookieMaxAge),
      httpOnly: false as const,
    },
    ...cookies,
  ];
}

/** True when an account flow's answer opens or replaces a browser session. */
export function setsSession(answer: RecoveryAnswer): boolean {
  return (
    answer.kind === "signed_in" ||
    (answer.kind === "next_page" &&
      answer.changes?.cookies.some(
        ({ name, maxAge }) => maxAge > 0 && isSessionCookie(name),
      ) === true)
  );
}

export async function resendConfirmationEmail(
  form: ResendConfirmation,
): Promise<AuthState<AuthFlow>> {
  try {
    const store = await cookies();
    const answer = await host.auth.resendConfirmation(
      form,
      await readCookies(),
    );
    for (const cookie of answer.changes?.cookies ?? []) store.set(cookie);
    return answer.kind === "sent"
      ? { ok: true, value: { kind: "email_sent" } }
      : {
          ok: false,
          code: answer.code,
          detail: answer.sentence,
          ...(answer.messageKey && { messageKey: answer.messageKey }),
          retryAt: answer.retryAt,
        };
  } catch (error) {
    return refused(error);
  }
}

export async function readCookies(): Promise<SessionCookies> {
  const store = await cookies();
  // A cookie expired earlier in the request stays in the store with an empty value.
  return Object.fromEntries(
    store
      .getAll()
      .filter(({ value }) => value !== "")
      .map(({ name, value }) => [name, value]),
  );
}

export type ExpectedAccount = { email: string; accountId?: string };

export const expectedAccountSchema = z.object({
  email: z.string().min(1),
  accountId: z.string().min(1).optional(),
});

export function liveCookies(changes: readonly CookieChange[]): SessionCookies {
  return Object.fromEntries(
    changes
      .filter(({ maxAge }) => maxAge > 0)
      .map(({ name, value }) => [name, value]),
  );
}

export type AccountMatch = "match" | "mismatch" | "unavailable";

/** Verifies an opened session matches the account the reset page named without installing cookies. */
export async function matchesExpectedAccount(
  opened: readonly CookieChange[],
  expected: ExpectedAccount,
): Promise<AccountMatch> {
  const session = await host.session.read(liveCookies(opened));
  if (session.kind === "unreachable") return "unavailable";
  if (session.kind !== "signed_in") return "mismatch";
  if (expected.accountId)
    return session.userId === expected.accountId ? "match" : "mismatch";
  if (!isReleased("profile", await readReleasedSurfaces())) return "mismatch";
  try {
    const profile = await call(getProfile, {}, { token: session.accessToken });
    return profile.email !== null &&
      profile.email.toLowerCase() === expected.email.toLowerCase()
      ? "match"
      : "mismatch";
  } catch (error) {
    if (error instanceof WebApiError)
      return error.kind !== "problem" || error.status >= 500
        ? "unavailable"
        : "mismatch";
    throw error;
  }
}

export async function localAuthAction(
  run: () => Promise<RecoveryAnswer>,
  options: {
    device?: boolean;
    keepSession?: boolean;
    receipt?: EmailReceipt;
    signedInNext?: string;
    /** Set when the built-in minimum-length rule applies, to flag a server minimum refusal without comparing words. */
    builtInPassword?: string;
    /** Rejects an opened session before replacing the current browser session or writing cookies. */
    verifySession?: (cookies: readonly CookieChange[]) => Promise<AccountMatch>;
  } = {},
): Promise<AuthState<AuthFlow> & { signUp?: string }> {
  let answer: RecoveryAnswer;
  try {
    const store = await cookies();
    const snapshot = await readCookies();
    const { result, change } = options.device
      ? await startDevice(run)
      : { result: await run(), change: null };

    if (result.kind === "refused") {
      for (const cookie of result.changes?.cookies ?? []) store.set(cookie);
      const isPasswordRule =
        result.code === "validation.failed" &&
        result.field === "password" &&
        options.builtInPassword !== undefined &&
        Array.from(options.builtInPassword.normalize("NFKC")).length < 12;
      return {
        ok: false,
        code: result.code,
        detail: result.sentence,
        ...(result.messageKey && { messageKey: result.messageKey }),
        fields: result.field
          ? {
              [result.field === "time_zone" ? "timeZone" : result.field]: {
                ...(result.messageKey
                  ? { messageKey: result.messageKey }
                  : { detail: result.sentence }),
                ...(isPasswordRule && { isRule: true }),
              },
            }
          : undefined,
        suggestion: result.suggestion,
        retryAt: result.retryAt,
      };
    }

    if (
      result.kind === "next_page" &&
      result.page === "check_email" &&
      options.receipt?.requireSignUp &&
      !opaqueCode.safeParse(result.signUp).success
    )
      return { ok: false, code: "unavailable" };

    if (options.verifySession && result.kind === "signed_in") {
      const verdict = await options.verifySession(result.changes.cookies);
      if (verdict === "unavailable") return { ok: false, code: "unavailable" };
      if (verdict === "mismatch") {
        await host.auth
          .signOut(liveCookies(result.changes.cookies))
          .catch(() => undefined);
        return { ok: false, code: "sign_in.failed" };
      }
    }

    const replaced =
      !options.keepSession && setsSession(result)
        ? await endReplacedSession(snapshot)
        : undefined;
    // Next.js controls cache headers on POST action responses.
    for (const cookie of mergeCookieChanges(replaced, result.changes, change))
      store.set(cookie);
    const finishesSignIn =
      (result.kind === "signed_in" && !result.keepLanguage) ||
      (result.kind === "next_page" &&
        setsSession(result) &&
        result.page !== "second_step");
    if (result.kind === "signed_in") store.set(clearFreshChallenge());
    if (finishesSignIn || result.kind === "password_saved")
      store.set(cookieChange(languageCookie, "", 0));
    answer = result;
  } catch (error) {
    return refused(error);
  }

  if (answer.kind === "signed_in")
    redirect(
      (await signedInAddress(options.signedInNext ?? answer.next)).href,
      RedirectType.replace,
    );
  if (answer.kind === "email_confirmed")
    return {
      ok: true,
      value: {
        kind: "email_confirmed",
        otherAddressPending: answer.otherAddressPending,
      },
    };
  if (answer.kind === "password_saved") {
    const next = await signedInAddress(routePath("start"));
    return {
      ok: true,
      value: { kind: "password_saved", continueHref: next.href },
    };
  }
  if (answer.page === "oidc" || answer.page === "hosted") {
    const href = documentAddress(answer.address);
    return href
      ? { ok: true, value: { kind: "document", href } }
      : { ok: false, code: "unavailable" };
  }
  const destination = localAuthDestination(answer);
  if (
    answer.page === "check_email" &&
    options.receipt &&
    matchesEmailReceipt(destination, await requestAddress(), options.receipt)
  )
    return {
      ok: true,
      value: { kind: "email_sent" },
      ...(options.receipt.requireSignUp && { signUp: answer.signUp }),
    };
  redirect(destination.href, RedirectType.replace);
}
