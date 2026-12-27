"use client";

import { formats } from "@lorebay/ui/format";
import { useLocale, useTranslations } from "#translator";
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type SubmitEvent,
} from "react";

import type { WebMessageKey } from "../../../messages";
import { refusalText } from "../../shell/action-result";
import {
  DownloadStartedView,
  signInNotice,
} from "../../views/account/accounts/sign-in/sign-in-view";
import type {
  AccountBusy,
  AccountNotice,
} from "../../views/account/accounts/sign-up/account-parts";
import {
  validation,
  type FieldRefusal,
} from "../../views/account/accounts/sign-up/account-validation";
import type { AccountEntry } from "../../views/account/accounts/sign-up/entry-context";
import type { AuthState } from "./auth-action";
import { useStripCode } from "./use-auth-submission";

export function DocumentContinuation({
  href,
  showFallback = true,
}: {
  href?: string;
  showFallback?: boolean;
}) {
  const t = useTranslations();
  const opened = useRef<string>(undefined);
  useEffect(() => {
    if (!href || opened.current === href) return;
    opened.current = href;
    window.location.assign(href);
  }, [href]);

  return href ? (
    <noscript>
      <meta httpEquiv="refresh" content={`0; url=${href}`} />
      {showFallback && <a href={href}>{t("web.account.entry.continueLink")}</a>}
    </noscript>
  ) : null;
}

export function DownloadStarted({
  href,
  continueHref,
}: {
  href: string;
  continueHref: string;
}) {
  const root = useRef<HTMLDivElement>(null);
  // The pressed button leaves with the form, so focus moves to the outcome heading.
  useLayoutEffect(() => {
    const heading = root.current?.querySelector("h1");
    if (!heading) return;
    heading.tabIndex = -1;
    heading.focus({ preventScroll: true });
  }, []);

  return (
    <div ref={root}>
      <DocumentContinuation href={href} showFallback={false} />
      <DownloadStartedView downloadHref={href} continueHref={continueHref} />
    </div>
  );
}

/** True when `BotCheck` reports a failure or refusal for the same refused answer. */
export function refusalOutdated(
  result: AuthState<unknown, unknown> | null,
  outdated: unknown,
) {
  return (
    result === outdated &&
    result?.ok === false &&
    result.code === "bot_check.failed"
  );
}

export const utcTime = (at: string | number, locale = "en") =>
  `${formats(locale, "UTC").time(at)} UTC`;

function LockedText({ at }: { at: string }) {
  const locale = useLocale();
  return signInNotice({
    kind: "locked",
    retryTime: utcTime(Math.ceil(Date.parse(at) / 60_000) * 60_000, locale),
  }).message;
}

function RefusalNoticeText({
  result,
}: {
  result: {
    code?: string;
    messageKey?: WebMessageKey;
    detail?: string;
    locale?: string;
  };
}) {
  const t = useTranslations();
  const locale = useLocale();
  const detail =
    result.locale && result.locale !== locale ? undefined : result.detail;
  return (
    refusalText(t, { messageKey: result.messageKey, detail }) ??
    t(
      result.code === "bot_check.failed"
        ? validation.securityCheck
        : validation.retry,
    )
  );
}

export function lockedNotice({
  detail,
  messageKey,
  retryAt,
}: {
  detail?: string;
  messageKey?: WebMessageKey;
  retryAt?: string;
}): AccountNotice {
  return retryAt
    ? { tone: "warning", message: <LockedText at={retryAt} /> }
    : {
        tone: "warning",
        message: messageKey ? (
          <RefusalNoticeText result={{ messageKey, detail }} />
        ) : (
          detail
        ),
      };
}

export function refusalNotice(
  result: AuthState<unknown, unknown> | null,
  outdated?: unknown,
): AccountNotice | undefined {
  if (!result || result.ok || result.fields) return undefined;
  if (refusalOutdated(result, outdated)) return undefined;
  if (result.code === "sign_in.locked") return lockedNotice(result);
  return { message: <RefusalNoticeText result={result} /> };
}

/** Translates structured field refusals at render, keeping object identity stable while typing. */
export function useFieldWords(
  fields?: Readonly<Record<string, FieldRefusal>>,
  passwordRule?: string,
): Record<string, string> | undefined {
  const t = useTranslations();
  const locale = useLocale();
  return useMemo(() => {
    if (!fields) return undefined;
    const words: Record<string, string> = {};
    for (const [name, refusal] of Object.entries(fields)) {
      if (refusal.isRule && name === "password" && passwordRule) {
        words[name] = passwordRule;
        continue;
      }
      const detail =
        refusal.detailLocale && refusal.detailLocale !== locale
          ? undefined
          : refusal.detail;
      const text = refusalText(t, { messageKey: refusal.messageKey, detail });
      if (text !== undefined) words[name] = text;
    }
    return words;
  }, [fields, locale, passwordRule, t]);
}

/** These ask for the same details again, so the typed password stays. */
const sameAgain = new Set([
  "bot_check.failed",
  "idempotency.in_progress",
  "unavailable",
]);

/** The answer, where it refused what was typed and the password is typed again. */
export function refusedPassword(result: AuthState<unknown, unknown> | null) {
  if (result?.ok === false && !sameAgain.has(result.code)) return result;
}

/** Names the pending action, so only the button that started it shows progress. */
export function usePressedAction({
  pending,
  onSubmit,
}: {
  pending: boolean;
  onSubmit: (event: SubmitEvent<HTMLFormElement>) => void;
}) {
  const [pressed, setPressed] = useState<AccountBusy>("submit");
  return {
    busy: pending ? pressed : undefined,
    onSubmit: (event: SubmitEvent<HTMLFormElement>) => {
      onSubmit(event);
      if (!event.defaultPrevented) setPressed(pressedAction(event));
    },
  };
}

function pressedAction({
  currentTarget,
  nativeEvent,
}: SubmitEvent<HTMLFormElement>): AccountBusy {
  const form = new FormData(currentTarget, nativeEvent.submitter);
  const provider = form.get("provider");
  if (typeof provider === "string") return { provider };
  switch (form.get("intent")) {
    case "email_link":
      return "email-link";
    case "resend":
    case "resend_email_link":
      return "resend";
    default:
      return "submit";
  }
}

export function HiddenFields({
  values,
}: {
  values: Readonly<Record<string, string | undefined>>;
}) {
  return Object.entries(values).map(([name, value]) =>
    value === undefined ? null : (
      <input key={name} type="hidden" name={name} value={value} />
    ),
  );
}

const entryKey = "lorebay-account-entry";

export function openAuthEntry(href: string, entry: AccountEntry) {
  try {
    if (entry.email)
      window.sessionStorage.setItem(
        entryKey,
        new URL(href).pathname + "\n" + entry.email,
      );
    else window.sessionStorage.removeItem(entryKey);
  } catch {
    // The address still opens when browser storage is unavailable.
  }
  window.location.assign(href);
}

export function useEntryDraft(
  email: string | undefined,
  setEmail: (value: string) => void,
) {
  useEffect(() => {
    try {
      const value = window.sessionStorage.getItem(entryKey);
      const marker = window.location.pathname + "\n";
      if (value?.startsWith(marker)) {
        window.sessionStorage.removeItem(entryKey);
        if (!email) setEmail(value.slice(marker.length));
      }
    } catch {
      // The form remains editable when browser storage is unavailable.
    }
  }, [email, setEmail]);
}

export function StripCode() {
  useStripCode();
  return null;
}

function subscribeHydration() {
  return () => {};
}

export function useHydrated() {
  return useSyncExternalStore(
    subscribeHydration,
    () => true,
    () => false,
  );
}
