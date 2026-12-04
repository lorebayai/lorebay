"use client";

import { useEffect, useRef, useSyncExternalStore } from "react";

import type { AccountNotice } from "../../views/account/accounts/sign-up/account-parts";
import type { AccountEntry } from "../../views/account/accounts/sign-up/entry-context";
import { retryMessage } from "../../views/account/accounts/sign-up/account-validation";
import type { AuthState } from "./auth-action";
import { useStripCode } from "./use-auth-submission";

export function DocumentContinuation({
  href,
  showFallback = true,
}: {
  href?: string;
  showFallback?: boolean;
}) {
  const opened = useRef<string>(undefined);
  useEffect(() => {
    if (!href || opened.current === href) return;
    opened.current = href;
    window.location.assign(href);
  }, [href]);

  return href ? (
    <noscript>
      <meta httpEquiv="refresh" content={`0; url=${href}`} />
      {showFallback && <a href={href}>Continue</a>}
    </noscript>
  ) : null;
}

export function refusalNotice(
  result: AuthState<unknown, unknown> | null,
): AccountNotice | undefined {
  if (!result || result.ok || result.fields) return undefined;
  if (result.code === "bot_check.failed" && !result.detail)
    return {
      message: "We couldn’t finish the security check. Your details are kept.",
    };
  return { message: result.detail ?? retryMessage };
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
