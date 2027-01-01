"use client";

import { browserTimeZone, formats, type Formats } from "@lorebay/ui/format";
import { useEffect, useEffectEvent } from "react";
import { useHydrated } from "../auth/auth-forms";

export function useSecondStepClock(locale: string, profileZone?: string) {
  const hydrated = useHydrated();
  const zone = profileZone || (hydrated ? browserTimeZone() : undefined);
  return { format: formats(locale, zone || "UTC"), hasTimeZone: Boolean(zone) };
}

export function formatSecondStepRetry(
  format: Formats,
  hasTimeZone: boolean,
  retryAt?: string,
): string | undefined {
  if (!retryAt) return undefined;
  const parsed = Date.parse(retryAt);
  if (!Number.isFinite(parsed)) return undefined;
  const at = Math.ceil(parsed / 60_000) * 60_000;
  const clock =
    format.isoDay(at) === format.isoDay(Date.now())
      ? format.time(at)
      : format.dateTime(at, { dateStyle: "medium", timeStyle: "short" });
  return `⁨${hasTimeZone ? clock : `${clock} UTC`}⁩`;
}

export function useSecondStepLock<Identity>(
  retryAt: string | undefined,
  identity: Identity,
  onExpire: (expired: Identity) => void,
) {
  const expire = useEffectEvent(onExpire);
  useEffect(() => {
    if (!retryAt) return;
    const deadline = Date.parse(retryAt);
    if (!Number.isFinite(deadline)) return;
    let timer: number | undefined;
    let elapsed = false;
    function tick() {
      window.clearTimeout(timer);
      if (elapsed) return;
      const remaining = deadline - Date.now();
      if (remaining > 0) {
        timer = window.setTimeout(tick, Math.min(remaining, 2_147_483_647));
      } else {
        elapsed = true;
        expire(identity);
      }
    }
    timer = window.setTimeout(tick, 0);
    document.addEventListener("visibilitychange", tick);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", tick);
    };
  }, [identity, retryAt]);
}
